//! TEXTURE (LuaTextureFunc / LuaTexture, FDK CTexture): creation, the per-handle draw state and the
//! Draw family. Mirrors `OpenTaiko/src/Lua/Classes/LuaTexture.cs` and `FDK/src/04.Graphics/CTexture.cs`.
//!
//! Deviations kept on purpose and listed in the unsupported report: loads are synchronous (the
//! `Ready` flag therefore equals `Loaded`), `maxSize` options are ignored, and the noise effect and
//! gradient maps are stored but not drawn.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Weak};

use mlua::{Lua, MultiValue, Result, UserData, UserDataFields, UserDataMethods, Value};
use tja_render::sprite::{draw_sprite, tint_from_unit_rgb, SpriteStyle};
use tja_render::{BlendMode, Texture, TextureStorage};

use tja_skin::fonts::{draw_lua_text, LuaText, TextPath};

use super::text::MainFont;
use crate::api::character_script::CharaDrawMemo;
use crate::api::color::{active_gradient, gradient_from_value, map_rgba, ActiveGradient};
use crate::ctx::Ctx;
use crate::world::World;

/// Textures recoloured by a gradient map, kept for the frames that draw them. An entry pins both the
/// source and the mapped image, so its key (the two storage addresses) cannot be reused meanwhile.
#[derive(Default)]
pub struct GradientMapped {
    entries: RefCell<Vec<(usize, usize, Texture, Texture)>>,
}
crate::single_thread!(GradientMapped);

const GRADIENT_CACHE_LIMIT: usize = 8;

/// The image as `CTexture` samples it under a gradient: each texel recoloured by its luminance
/// (`CGradientMap.MapRgba`). The mapping runs on the texels before the draw's filter, not on the
/// filtered samples the PC shader sees; the difference shows only inside the filter's edges.
fn gradient_mapped(world: &World, image: &Texture, gradient: &Arc<ActiveGradient>) -> Texture {
    let key = (
        Arc::as_ptr(&image.shared_storage()) as usize,
        Arc::as_ptr(gradient) as usize,
    );
    let cache = world.state::<GradientMapped>();
    if let Some(entry) = cache.entries.borrow().iter().find(|e| (e.0, e.1) == key) {
        return entry.3.clone();
    }
    let mut rgba = Vec::with_capacity(image.pixels.len() * 4);
    for p in image.pixels.iter() {
        rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]);
    }
    map_rgba(&gradient.lut[..], gradient.blend, &mut rgba);
    let pixels = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| {
            (u32::from(c[3]) << 24)
                | (u32::from(c[0]) << 16)
                | (u32::from(c[1]) << 8)
                | u32::from(c[2])
        })
        .collect();
    let mapped = Texture::from_argb(image.width, image.height, pixels);
    mapped.set_report_origin(tja_render::TextureOrigin::LuaImage);
    let mut entries = cache.entries.borrow_mut();
    if entries.len() >= GRADIENT_CACHE_LIMIT {
        entries.remove(0);
    }
    entries.push((key.0, key.1, image.clone(), mapped.clone()));
    mapped
}

/// Where a Lua texture was made, counted for the memory diagnostic (debug builds log it).
#[derive(Clone, Copy)]
pub enum Origin {
    File = 0,
    Image = 1,
    Text = 2,
    Canvas = 3,
    Shared = 4,
    Character = 5,
    Video = 6,
}

const ORIGIN_NAMES: [&str; 7] = [
    "file",
    "image",
    "text",
    "canvas",
    "shared",
    "character",
    "video",
];
static ORIGIN_COUNTS: [std::sync::atomic::AtomicU64; 7] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 7];

pub fn count_origin(origin: Origin) {
    ORIGIN_COUNTS[origin as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn origin_counts() -> String {
    ORIGIN_NAMES
        .iter()
        .zip(ORIGIN_COUNTS.iter())
        .map(|(name, count)| {
            format!(
                "{name}={}",
                count.load(std::sync::atomic::Ordering::Relaxed)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The decoded image of a handle. A file-backed image is kept weak: the skin file cache owns
/// the pixels under its byte budget, and a handle that outlives an eviction reloads the file
/// (a cache hit while it is still cached). A generated image (canvas, baked text) is strong.
#[derive(Clone)]
pub enum TextureImage {
    /// The empty handle (`TEXTURE:CreateTexture()`, or a failed load).
    Empty,
    Strong(Texture),
    /// Pixels owned elsewhere (the video player's current frame): the handle only borrows them,
    /// so a garbage handle cannot pin a whole frame's decoded pixels until the Lua GC runs.
    Weak(Weak<TextureStorage>),
    File {
        path: PathBuf,
        weak: Weak<TextureStorage>,
        failed: bool,
    },
}

impl TextureImage {
    /// The image, reloading a file-backed one whose weak handle died.
    fn get(&mut self) -> Option<Texture> {
        match self {
            TextureImage::Empty => None,
            TextureImage::Strong(texture) => Some(texture.clone()),
            TextureImage::Weak(weak) => Texture::from_weak(weak),
            TextureImage::File { path, weak, failed } => {
                if let Some(texture) = Texture::from_weak(weak) {
                    return Some(texture);
                }
                if *failed {
                    return None;
                }
                match tja_skin::texture::from_file(path) {
                    Ok(texture) => {
                        *weak = texture.downgrade();
                        Some(texture)
                    }
                    Err(_) => {
                        *failed = true;
                        None
                    }
                }
            }
        }
    }
}

/// What a texture handle holds: the decoded image (empty = the empty handle) and CTexture's state.
#[derive(Clone)]
pub struct TextureState {
    image: TextureImage,
    /// `_opacity`: the integer byte CTexture keeps (`SetOpacity` stores `(int)(opacity * 255)`).
    opacity: u8,
    /// `vcScaleRatio`.
    scale: (f32, f32),
    /// `color4` red/green/blue, 0..1.
    color: (f32, f32, f32),
    /// `fZAxisCenterRotate` in degrees.
    rotation: f32,
    blend: BlendMode,
    /// Wrap mode name as the Lua API reports it (`Edge`, `Border`, `Repeat`, `Mirror`).
    wrap: &'static str,
    /// `bUseNoiseEffect`: stored, not drawn yet.
    noise: bool,
    /// The per-texture gradient map (`SetGradientMap`); the active global one wins over it.
    gradient: Option<Arc<ActiveGradient>>,
    /// A `GetText` line: drawn through the shared string-texture text route while the state is unchanged.
    text: Option<TextDraw>,
}

/// The line a `GetText` texture was baked from (`TextObject::title`). Its bitmap gives the size scripts
/// read; its drawing goes through `tja_skin::fonts::draw_lua_text`, the route the hand-written screens use.
#[derive(Clone)]
pub struct TextDraw {
    pub font: Rc<MainFont>,
    pub text: String,
    pub points: f32,
    pub fill: u32,
    pub outline: u32,
    pub max_width: f32,
    /// The scale `GetText` gave the bitmap (its squish); a `SetScale` after that draws the bitmap instead.
    pub bake_scale: (f32, f32),
}

impl TextureState {
    /// A handle with an image and CTexture's constructor defaults.
    pub fn with_image(image: Texture) -> TextureState {
        TextureState {
            image: TextureImage::Strong(image),
            opacity: 255,
            scale: (1.0, 1.0),
            color: (1.0, 1.0, 1.0),
            rotation: 0.0,
            blend: BlendMode::Normal,
            wrap: "Repeat",
            noise: false,
            gradient: None,
            text: None,
        }
    }

    /// A handle over a file: `path` is the decoded source, `image` its current pixels.
    pub fn with_file(path: PathBuf, image: Texture) -> TextureState {
        TextureState {
            image: TextureImage::File {
                path,
                weak: image.downgrade(),
                failed: false,
            },
            opacity: 255,
            scale: (1.0, 1.0),
            color: (1.0, 1.0, 1.0),
            rotation: 0.0,
            blend: BlendMode::Normal,
            wrap: "Repeat",
            noise: false,
            gradient: None,
            text: None,
        }
    }

    /// A handle that borrows pixels owned elsewhere (the video player's current frame cache):
    /// it draws while the owner still holds them and becomes empty after.
    pub fn with_weak(weak: Weak<TextureStorage>) -> TextureState {
        TextureState {
            image: TextureImage::Weak(weak),
            opacity: 255,
            scale: (1.0, 1.0),
            color: (1.0, 1.0, 1.0),
            rotation: 0.0,
            blend: BlendMode::Normal,
            wrap: "Repeat",
            noise: false,
            gradient: None,
            text: None,
        }
    }

    /// The empty handle (`TEXTURE:CreateTexture()`, or a failed load).
    pub fn empty() -> TextureState {
        TextureState {
            image: TextureImage::Empty,
            opacity: 255,
            scale: (0.0, 0.0),
            color: (0.0, 0.0, 0.0),
            rotation: 0.0,
            blend: BlendMode::Normal,
            wrap: "",
            noise: false,
            gradient: None,
            text: None,
        }
    }

    /// The same handle state with a horizontal and vertical draw scale (GetText's squish is one).
    pub fn with_scale(mut self, x: f32, y: f32) -> TextureState {
        self.scale = (x, y);
        self
    }

    /// The same handle state drawn as the text line it was baked from.
    pub fn with_text(mut self, text: TextDraw) -> TextureState {
        self.text = Some(text);
        self
    }

    fn style(&self) -> SpriteStyle {
        SpriteStyle {
            opacity: f32::from(self.opacity) / 255.0,
            tint: tint_from_unit_rgb(self.color.0, self.color.1, self.color.2),
            rotation_degrees: self.rotation,
            blend: self.blend,
        }
    }
}

/// Where the named anchor point of a draw sits on the scaled quad (`RefPnt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    UpLeft,
    Up,
    UpRight,
    Left,
    Center,
    Right,
    DownLeft,
    Down,
    DownRight,
}

impl Anchor {
    /// `anchor.ToLower()` lookup; an unknown name is the top-left corner (`_ => UpLeft`).
    pub fn parse(name: &str) -> Anchor {
        match name.to_ascii_lowercase().as_str() {
            "top" => Anchor::Up,
            "topright" => Anchor::UpRight,
            "left" => Anchor::Left,
            "center" => Anchor::Center,
            "right" => Anchor::Right,
            "bottomleft" => Anchor::DownLeft,
            "bottom" => Anchor::Down,
            "bottomright" => Anchor::DownRight,
            _ => Anchor::UpLeft,
        }
    }

    /// The offset from the top-left corner to the anchor point. `full` is `rect.Width * scale` and
    /// `half` is `rect.Width / 2 * scale`: CTexture divides the int width first (`Rectangle` is an int
    /// rectangle), so an odd width centres on a whole pixel (CTexture.cs:1299-1333).
    /// The anchor point as a fraction of the box (0 = left or top, 1 = right or bottom).
    fn fraction(self) -> (f32, f32) {
        match self {
            Anchor::UpLeft => (0.0, 0.0),
            Anchor::Up => (0.5, 0.0),
            Anchor::UpRight => (1.0, 0.0),
            Anchor::Left => (0.0, 0.5),
            Anchor::Center => (0.5, 0.5),
            Anchor::Right => (1.0, 0.5),
            Anchor::DownLeft => (0.0, 1.0),
            Anchor::Down => (0.5, 1.0),
            Anchor::DownRight => (1.0, 1.0),
        }
    }

    fn offset(self, full: (f32, f32), half: (f32, f32)) -> (f32, f32) {
        let ((fw, fh), (hw, hh)) = (full, half);
        match self {
            Anchor::UpLeft => (0.0, 0.0),
            Anchor::Up => (hw, 0.0),
            Anchor::UpRight => (fw, 0.0),
            Anchor::Left => (0.0, hh),
            Anchor::Center => (hw, hh),
            Anchor::Right => (fw, hh),
            Anchor::DownLeft => (0.0, fh),
            Anchor::Down => (hw, fh),
            Anchor::DownRight => (fw, fh),
        }
    }
}

/// A Lua texture handle. Draw calls go to the frame the host is drawing (no-op outside `draw`).
pub struct LuaTexture {
    state: Rc<RefCell<TextureState>>,
    world: Rc<World>,
}

crate::single_thread!(LuaTexture);
// mlua's userdata storage requires `Sync` as well (same single-thread contract as `Send`).
unsafe impl Sync for LuaTexture {}

/// A source rectangle in texels: (x, y, width, height).
type Source = (i64, i64, i64, i64);

impl LuaTexture {
    pub fn new(world: &Rc<World>, state: TextureState) -> LuaTexture {
        LuaTexture {
            state: Rc::new(RefCell::new(state)),
            world: world.clone(),
        }
    }

    fn loaded(&self) -> bool {
        self.state.borrow_mut().image.get().is_some()
    }

    /// `DrawRectAtAnchor` core: `source` (None = the whole image) with `anchor` on (x, y).
    /// `CTexture.t2DScaledDraw`: the size is the source size times the scale, the anchor offset is
    /// taken on that scaled size, and the quad rotates about its centre.
    fn draw(&self, x: f32, y: f32, source: Option<Source>, anchor: Anchor) {
        // A `GetText` line that the script has not restyled draws through the shared text route.
        let line = {
            let mut state = self.state.borrow_mut();
            let image = state.image.get();
            state
                .text
                .as_ref()
                .filter(|text| {
                    // A source is the whole bitmap for a text line (`GetText():DrawAtAnchor`), or none.
                    let whole = image.as_ref().is_some_and(|image| {
                        source.is_none_or(|(sx, sy, sw, sh)| {
                            sx == 0
                                && sy == 0
                                && sw == image.width as i64
                                && sh == image.height as i64
                        })
                    });
                    whole
                        && state.scale == text.bake_scale
                        && state.rotation == 0.0
                        && state.color == (1.0, 1.0, 1.0)
                        && state.blend == BlendMode::Normal
                        && state.gradient.is_none()
                })
                .map(|text| (text.clone(), f32::from(state.opacity) / 255.0))
        };
        if let Some((text, opacity)) = line {
            self.draw_line(&text, opacity, x, y, anchor);
            return;
        }
        let (image, style, gradient, scale) = {
            let mut state = self.state.borrow_mut();
            let Some(image) = state.image.get() else {
                return;
            };
            let gradient = active_gradient(&self.world).or_else(|| state.gradient.clone());
            (image, state.style(), gradient, state.scale)
        };
        let (image_w, image_h) = (image.width as i64, image.height as i64);
        let (rx, ry, rw, rh) = source.unwrap_or((0, 0, image_w, image_h));
        if rw <= 0 || rh <= 0 {
            return;
        }
        // Outside the image the texels would wrap or clamp in GL; the Pocket path clamps the rectangle.
        let x0 = rx.clamp(0, image_w);
        let y0 = ry.clamp(0, image_h);
        let x1 = rx.saturating_add(rw).clamp(0, image_w);
        let y1 = ry.saturating_add(rh).clamp(0, image_h);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (sx, sy) = scale;
        let dw = (rw as f32) * sx;
        let dh = (rh as f32) * sy;
        // `rect.Width / 2` is an int division in C# (the rectangle is an int one), then times the scale.
        let half = (((rw / 2) as f32) * sx, ((rh / 2) as f32) * sy);
        let (ox, oy) = anchor.offset((dw, dh), half);
        let source = (
            x0 as usize,
            y0 as usize,
            (x1 - x0) as usize,
            (y1 - y0) as usize,
        );
        // CTexture.cs:1413: the active global map wins over the texture's own.
        let gradient_active = gradient.is_some();
        let drawn = match gradient {
            Some(gradient) => gradient_mapped(&self.world, &image, &gradient),
            None => image,
        };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::hash::DefaultHasher::new();
            drawn.id().hash(&mut hasher);
            source.hash(&mut hasher);
            (x - ox).to_bits().hash(&mut hasher);
            (y - oy).to_bits().hash(&mut hasher);
            dw.to_bits().hash(&mut hasher);
            dh.to_bits().hash(&mut hasher);
            style.opacity.to_bits().hash(&mut hasher);
            style.tint.hash(&mut hasher);
            style.rotation_degrees.to_bits().hash(&mut hasher);
            (style.blend as u8).hash(&mut hasher);
            hasher.finish()
        };
        self.world.with_frame(|frame| {
            let _timer = crate::profile::Timed::new(&self.world, crate::profile::Section::Texture);
            let memo = self.world.state::<CharaDrawMemo>();
            let rect = if gradient_active || style.rotation_degrees != 0.0 {
                None
            } else {
                Some((x - ox, y - oy, dw, dh))
            };
            memo.draw(frame, key, rect.unwrap_or((0.0, 0.0, 0.0, 0.0)), |frame| {
                draw_sprite(frame, &drawn, source, x - ox, y - oy, dw, dh, style)
            });
        });
    }

    /// One `GetText` line through `draw_lua_text` with the string-texture path: the same function and
    /// geometry the hand-written screens draw their text with (anchored on the padded box, not truncated).
    fn draw_line(&self, text: &TextDraw, opacity: f32, x: f32, y: f32, anchor: Anchor) {
        let style = LuaText {
            text: &text.text,
            position: (x, y),
            anchor: anchor.fraction(),
            points: text.points,
            scale: 1.0,
            max_width: text.max_width,
            fill: text.fill,
            outline: text.outline,
            outline_scale: 1.0,
            box_anchor: true,
            opacity,
            shadow: None,
            nudge: 0.0,
            path: TextPath::StringTexture,
        };
        text.font.with(&self.world, |font| {
            self.world.with_frame(|frame| {
                let _timer = crate::profile::Timed::new(&self.world, crate::profile::Section::Text);
                draw_lua_text(font, frame, &style, 1.0);
            })
        });
    }

    /// `Draw` / `DrawRect`: `CTexture.t2DDraw(float, float, RectangleF)` keeps the position's fraction
    /// (LuaTexture.cs:32-39: the engine never floors, so a moving sprite does not snap).
    fn draw_at(&self, x: f64, y: f64, source: Option<Source>) {
        self.draw(x as f32, y as f32, source, Anchor::UpLeft);
    }

    /// `Draw(x, y)` with a one-off tint and opacity byte, as `LuaText.DrawDirect` sets them around
    /// each glyph's `Draw` (`SetColor`, `SetOpacity`, then `Draw`) and restores them afterwards.
    pub(crate) fn draw_with_tint(&self, x: f64, y: f64, tint: (f32, f32, f32), opacity_byte: u8) {
        let saved = {
            let mut state = self.state.borrow_mut();
            let saved = (state.color, state.opacity);
            state.color = tint;
            state.opacity = opacity_byte;
            saved
        };
        self.draw_at(x, y, None);
        let mut state = self.state.borrow_mut();
        state.color = saved.0;
        state.opacity = saved.1;
    }

    /// The image's pixel width (the unscaled `Width`), or `None` on an empty handle.
    pub(crate) fn width(&self) -> Option<i64> {
        self.state.borrow_mut().image.get().map(|i| i.width as i64)
    }
}

impl UserData for LuaTexture {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        add_texture_fields(fields);
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        add_texture_methods(methods);
    }
}

/// Anything that is a texture to Lua (a plain handle, or a canvas that keeps its pixels in one).
/// `add_texture_fields` / `add_texture_methods` register the whole texture surface for such a type.
pub trait AsTexture: 'static {
    fn texture(&self) -> &LuaTexture;
}

impl AsTexture for LuaTexture {
    fn texture(&self) -> &LuaTexture {
        self
    }
}

/// The read-only fields of a texture (`Loaded`, `Width`, ...).
pub fn add_texture_fields<T: AsTexture, F: UserDataFields<T>>(fields: &mut F) {
    fields.add_field_method_get("Loaded", |_, this| Ok(this.texture().loaded()));
    // Synchronous loads: the pixels are there as soon as the size is (see the module note).
    fields.add_field_method_get("Ready", |_, this| Ok(this.texture().loaded()));
    fields.add_field_method_get("Width", |_, this| {
        Ok(this
            .texture()
            .state
            .borrow_mut()
            .image
            .get()
            .map_or(-1, |i| i.width as i64))
    });
    fields.add_field_method_get("Height", |_, this| {
        Ok(this
            .texture()
            .state
            .borrow_mut()
            .image
            .get()
            .map_or(-1, |i| i.height as i64))
    });
    // No GL object exists on this path; scripts only compare it against 0.
    fields.add_field_method_get("Pointer", |_, _| Ok(0i64));
}

/// The texture methods (`Draw` family, getters and setters, `Dispose`).
pub fn add_texture_methods<T: AsTexture, M: UserDataMethods<T>>(methods: &mut M) {
    methods.add_method("Draw", |_, this, (x, y): (f64, f64)| {
        this.texture().draw_at(x, y, None);
        Ok(())
    });
    methods.add_method(
        "DrawRect",
        |_, this, (x, y, rx, ry, rw, rh): (f64, f64, f64, f64, f64, f64)| {
            this.texture()
                .draw_at(x, y, Some((rx as i64, ry as i64, rw as i64, rh as i64)));
            Ok(())
        },
    );
    methods.add_method(
        "DrawAtAnchor",
        |_, this, (x, y, anchor): (f64, f64, String)| {
            this.texture()
                .draw(x as f32, y as f32, None, Anchor::parse(&anchor));
            Ok(())
        },
    );
    methods.add_method(
        "DrawRectAtAnchor",
        |_, this, (x, y, rx, ry, rw, rh, anchor): (f64, f64, f64, f64, f64, f64, String)| {
            let source = (rx as i64, ry as i64, rw as i64, rh as i64);
            this.texture()
                .draw(x as f32, y as f32, Some(source), Anchor::parse(&anchor));
            Ok(())
        },
    );

    methods.add_method("GetScale", |lua, this, ()| {
        let mut state = this.texture().state.borrow_mut();
        let (x, y) = if state.image.get().is_some() {
            state.scale
        } else {
            (0.0, 0.0)
        };
        crate::api::math::new_vector2(lua, f64::from(x), f64::from(y))
    });
    methods.add_method("GetOpacity", |_, this, ()| {
        let mut state = this.texture().state.borrow_mut();
        Ok(if state.image.get().is_some() {
            f64::from(state.opacity) / 255.0
        } else {
            -1.0
        })
    });
    methods.add_method("GetColor", |_, this, ()| {
        let mut state = this.texture().state.borrow_mut();
        let (r, g, b) = if state.image.get().is_some() {
            state.color
        } else {
            (0.0, 0.0, 0.0)
        };
        Ok((r, g, b))
    });
    methods.add_method("GetRotation", |_, this, ()| {
        let mut state = this.texture().state.borrow_mut();
        Ok(if state.image.get().is_some() {
            state.rotation
        } else {
            0.0
        })
    });
    methods.add_method("GetBlendMode", |_, this, ()| {
        let mut state = this.texture().state.borrow_mut();
        Ok(match (state.image.get().is_some(), state.blend) {
            (false, _) => "???",
            (true, BlendMode::Normal) => "Normal",
            (true, BlendMode::Add) => "Add",
            (true, BlendMode::Multi) => "Multi",
            (true, BlendMode::Sub) => "Sub",
            (true, BlendMode::Screen) => "Screen",
        })
    });
    methods.add_method("GetWrapMode", |_, this, ()| {
        let mut state = this.texture().state.borrow_mut();
        Ok(if state.image.get().is_some() {
            state.wrap
        } else {
            "???"
        })
    });

    methods.add_method("SetScale", |_, this, (x, y): (f64, f64)| {
        this.texture()
            .with_image_state(|s| s.scale = (x as f32, y as f32));
        Ok(())
    });
    methods.add_method("SetOpacity", |_, this, opacity: f64| {
        // `(int)(opacity * 255)`; the GPU clamps the alpha, so the byte is clamped here.
        let byte = (opacity * 255.0).trunc().clamp(0.0, 255.0) as u8;
        this.texture().with_image_state(|s| s.opacity = byte);
        Ok(())
    });
    methods.add_method("SetColor", |_, this, args: MultiValue| {
        let rgb = match args.len() {
            1 => color_bytes(args.front()).map(|(r, g, b)| (r / 255.0, g / 255.0, b / 255.0)),
            _ => {
                let number = |i: usize| match args.get(i) {
                    Some(Value::Integer(n)) => Some(*n as f32),
                    Some(Value::Number(n)) => Some(*n as f32),
                    _ => None,
                };
                number(0)
                    .zip(number(1))
                    .zip(number(2))
                    .map(|((r, g), b)| (r, g, b))
            }
        };
        if let Some(rgb) = rgb {
            this.texture().with_image_state(|s| s.color = rgb);
        }
        Ok(())
    });
    methods.add_method("SetRotation", |_, this, angle: f64| {
        this.texture()
            .with_image_state(|s| s.rotation = angle as f32);
        Ok(())
    });
    methods.add_method("SetBlendMode", |_, this, mode: String| {
        let blend = match mode.to_ascii_lowercase().as_str() {
            "normal" => Some(BlendMode::Normal),
            "add" => Some(BlendMode::Add),
            "multi" => Some(BlendMode::Multi),
            "sub" => Some(BlendMode::Sub),
            "screen" => Some(BlendMode::Screen),
            _ => None,
        };
        if let Some(blend) = blend {
            this.texture().with_image_state(|s| s.blend = blend);
        }
        Ok(())
    });
    methods.add_method("SetWrapMode", |_, this, mode: String| {
        let wrap = match mode.to_ascii_lowercase().as_str() {
            "edge" => Some("Edge"),
            "border" => Some("Border"),
            "repeat" => Some("Repeat"),
            "mirror" => Some("Mirror"),
            _ => None,
        };
        if let Some(wrap) = wrap {
            this.texture().with_image_state(|s| s.wrap = wrap);
        }
        Ok(())
    });
    methods.add_method("SetUseNoiseEffect", |_, this, enabled: bool| {
        this.texture().with_image_state(|s| s.noise = enabled);
        Ok(())
    });
    // CTexture.SetGradientMap: a handle that is not a live GRADIENT clears the map (`TextureId` 0).
    methods.add_method("SetGradientMap", |_, this, gradient: Value| {
        let gradient = gradient_from_value(&gradient);
        this.texture().with_image_state(|s| s.gradient = gradient);
        Ok(())
    });
    methods.add_method("ClearGradientMap", |_, this, ()| {
        this.texture().with_image_state(|s| s.gradient = None);
        Ok(())
    });
    methods.add_method("Dispose", |_, this, ()| {
        this.texture().state.borrow_mut().image = TextureImage::Empty;
        Ok(())
    });
}

impl LuaTexture {
    /// Replaces the drawn image (a canvas publishes its pixels this way after each upload).
    pub fn set_image(&self, image: Option<Texture>) {
        self.state.borrow_mut().image = match image {
            Some(image) => TextureImage::Strong(image),
            None => TextureImage::Empty,
        };
    }

    /// The image being drawn, if the handle has one.
    pub fn image(&self) -> Option<Texture> {
        self.state.borrow_mut().image.get()
    }

    /// The setters of CTexture act only on a loaded texture (`_texture?.` in C#).
    fn with_image_state(&self, change: impl FnOnce(&mut TextureState)) {
        let mut state = self.state.borrow_mut();
        if state.image.get().is_some() {
            change(&mut state);
        }
    }
}

/// `R`, `G`, `B` bytes of a COLOR value (`LuaColor` userdata, as `color.rs` reads them) or of a
/// table with those fields.
fn color_bytes(value: Option<&Value>) -> Option<(f32, f32, f32)> {
    match value? {
        Value::UserData(_) => {
            let [r, g, b, _] = crate::api::color::read_color(value?)?;
            Some((r, g, b))
        }
        Value::Table(table) => {
            let channel = |key: &str| table.get::<f64>(key).ok().map(|v| v as f32);
            Some((channel("R")?, channel("G")?, channel("B")?))
        }
        _ => None,
    }
}

/// Makes a texture handle wrapping an already built image (CANVAS and TEXT hand their pixels over).
pub fn texture_from_image(lua: &Lua, ctx: &Ctx, image: Texture) -> Result<Value> {
    image.set_report_origin(tja_render::TextureOrigin::LuaImage);
    count_origin(Origin::Image);
    let handle = LuaTexture::new(ctx.world(), TextureState::with_image(image));
    Ok(Value::UserData(lua.create_userdata(handle)?))
}

/// Makes a texture handle over a file's decoded image: the handle keeps it weak, so the skin file
/// cache's budget stays the bound on decoded memory.
pub fn texture_from_file(lua: &Lua, ctx: &Ctx, path: &Path, image: Texture) -> Result<Value> {
    count_origin(Origin::File);
    let handle = LuaTexture::new(
        ctx.world(),
        TextureState::with_file(path.to_path_buf(), image),
    );
    Ok(Value::UserData(lua.create_userdata(handle)?))
}

/// Empty handle as a Lua value (a missing file, a failed load, an unavailable font).
pub fn empty_handle(lua: &Lua, ctx: &Ctx) -> Result<Value> {
    let handle = LuaTexture::new(ctx.world(), TextureState::empty());
    Ok(Value::UserData(lua.create_userdata(handle)?))
}

/// `CONTRACT`: `TEXTURE:CreateTexture` (`sync` is accepted for `CreateTextureSync`; both load now)
/// for `rel_path` resolved against the script folder. A missing or refused file gives the empty
/// handle, as the C# `LuaTextureFunc` does, so the caller always gets a usable value.
pub fn create_texture(lua: &Lua, ctx: &Ctx, rel_path: &str, _sync: bool) -> Result<Value> {
    let Some(path) = ctx.resolve_asset(rel_path) else {
        ctx.world().log(format!(
            "Lua Texture: '{rel_path}' leaves the skin folder, returning empty texture."
        ));
        return empty_handle(lua, ctx);
    };
    load_into_handle(lua, ctx, &path, rel_path)
}

/// Loads `path` (already resolved) and returns the handle, or the empty handle when it is not there.
fn load_into_handle(lua: &Lua, ctx: &Ctx, path: &Path, shown: &str) -> Result<Value> {
    if !path.is_file() {
        let note = if path.exists() {
            "exists but is not a file"
        } else {
            "not found, returning empty texture"
        };
        ctx.world().log(format!("Lua Texture: '{shown}' {note}."));
        return empty_handle(lua, ctx);
    }
    match tja_skin::texture::from_file(path) {
        Ok(image) => texture_from_file(lua, ctx, path, image),
        Err(error) => {
            ctx.pop_error(format!("Lua Texture failed to load: {error}"));
            empty_handle(lua, ctx)
        }
    }
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    table.set(
        "CreateTexture",
        lua.create_function(
            move |lua, (_this, path): (Value, Option<String>)| match path {
                None => empty_handle(lua, &c),
                Some(path) => create_texture(lua, &c, &path, false),
            },
        )?,
    )?;

    let c = ctx.clone();
    table.set(
        "CreateTextureSync",
        lua.create_function(move |lua, (_this, path): (Value, String)| {
            create_texture(lua, &c, &path, true)
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "CreateTextureFromAbsolutePath",
        lua.create_function(move |lua, (_this, path, _options): (Value, String, Option<Value>)| {
            match crate::api::resolve_absolute_path(&path) {
                Some(path) => load_into_handle(lua, &c, &path, &path.to_string_lossy()),
                None => {
                    c.world().log(format!("Lua Texture: '{path}' is not an absolute path, returning empty texture."));
                    empty_handle(lua, &c)
                }
            }
        })?,
    )?;

    let c = ctx.clone();
    table.set(
        "Exists",
        lua.create_function(move |_, (_this, path): (Value, String)| {
            Ok(c.resolve_asset(&path).is_some_and(|p| p.is_file()))
        })?,
    )?;

    lua.globals().set("TEXTURE", table)
}
