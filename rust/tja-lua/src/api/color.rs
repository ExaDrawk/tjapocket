//! COLOR, GRADIENT and SIZE.
//!
//! C# source: `OpenTaiko/src/Lua/Classes/LuaColor.cs`, `LuaGradientMap.cs`, `LuaSize.cs`;
//! `LuaGradientMapFunc` is registered as the `GRADIENT` global (`CLuaScript.cs:478`), the gradient
//! LUT/shader behaviour lives in `FDK/src/04.Graphics/CGradientMap.cs` (`BuildLut`, `MapRgba`)
//! and `CTexture.cs:1413` (`ActiveGradientMapId` wins over a texture's own map).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use mlua::{Lua, Result, Table, UserData, UserDataFields, UserDataMethods, Value};

use crate::ctx::Ctx;
use crate::world::World;

// ---------------------------------------------------------------------------------------------
// COLOR (`LuaColor`, `LuaColorFunc`)
// ---------------------------------------------------------------------------------------------

/// `LuaColor` (`LuaColor.cs:11-20`): four 0..=255 channels. Every consumer divides by 255
/// (`LuaTexture.SetColor` `R / 255f`, `LuaGlyphText.FromLua`), so [`read_color`] keeps the C# byte
/// range and [`read_color01`] exposes the 0..=1 form for drawing code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LuaColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl LuaColor {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> LuaColor {
        LuaColor { r, g, b, a }
    }
    pub const WHITE: LuaColor = LuaColor::new(255, 255, 255, 255);
    /// `Color.FromArgb(int)`: bits `AARRGGBB`; a value below `0x1000000` has alpha 0.
    pub const fn from_argb_bits(bits: u32) -> LuaColor {
        LuaColor {
            r: (bits >> 16) as u8,
            g: (bits >> 8) as u8,
            b: bits as u8,
            a: (bits >> 24) as u8,
        }
    }
}

impl Default for LuaColor {
    fn default() -> LuaColor {
        // `LuaColor` field initialisers default to 0xFF (LuaColor.cs:12-15)
        LuaColor::WHITE
    }
}

impl UserData for LuaColor {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        // helpers: one getter/setter pair per byte field
        fn field<F: UserDataFields<LuaColor>>(
            fields: &mut F,
            name: &str,
            get: fn(&LuaColor) -> u8,
            set: fn(&mut LuaColor, u8),
        ) {
            fields.add_field_method_get(name, move |_, this| Ok(get(this)));
            fields.add_field_method_set(name, move |_, this, v: f64| {
                set(this, channel(v));
                Ok(())
            });
        }
        field(fields, "R", |c| c.r, |c, v| c.r = v);
        field(fields, "G", |c| c.g, |c, v| c.g = v);
        field(fields, "B", |c| c.b, |c, v| c.b = v);
        field(fields, "A", |c| c.a, |c, v| c.a = v);
    }
}

/// Creates a `LuaColor` userdata value (used by `COLOR:*`, `PLAYSTATE`/`info` and others).
pub fn color_value(lua: &Lua, color: LuaColor) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(color)?))
}

/// Reads a `COLOR` value as `[R, G, B, A]` in **0..=255** (the C# `byte` fields).
pub fn read_color(value: &Value) -> Option<[f32; 4]> {
    match value {
        Value::UserData(ud) => ud
            .borrow::<LuaColor>()
            .ok()
            .map(|c| [c.r as f32, c.g as f32, c.b as f32, c.a as f32]),
        _ => None,
    }
}

/// Same colour in **0..=1** per channel (what `Color4` / `tUpdateColor4` take).
pub fn read_color01(value: &Value) -> Option<[f32; 4]> {
    read_color(value).map(|c| [c[0] / 255.0, c[1] / 255.0, c[2] / 255.0, c[3] / 255.0])
}

/// A C# `byte` argument (`NLua` converts the Lua number); clamped, rounded to the nearest integer.
fn channel(value: f64) -> u8 {
    (value.round() as i64).clamp(0, 255) as u8
}

/// `int.TryParse(value, NumberStyles.HexNumber, InvariantCulture)` + `Color.FromArgb`
/// (`LuaColor.cs:33-36`). Anything that is not 1..=8 hex digits (after trimming) is white.
fn parse_hex_color(value: &str) -> LuaColor {
    let text = value.trim();
    if text.is_empty() || text.len() > 8 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return LuaColor::WHITE;
    }
    match u32::from_str_radix(text, 16) {
        Ok(bits) => LuaColor::from_argb_bits(bits),
        Err(_) => LuaColor::WHITE,
    }
}

// ---------------------------------------------------------------------------------------------
// SIZE (`LuaSize`, `LuaSizeFunc`)
// ---------------------------------------------------------------------------------------------

/// `LuaSize` (`LuaSize.cs:4-17`): two `int` fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LuaSize {
    pub width: i64,
    pub height: i64,
}

impl UserData for LuaSize {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Width", |_, this| Ok(this.width));
        fields.add_field_method_set("Width", |_, this, v: f64| {
            this.width = v.round() as i64;
            Ok(())
        });
        fields.add_field_method_get("Height", |_, this| Ok(this.height));
        fields.add_field_method_set("Height", |_, this, v: f64| {
            this.height = v.round() as i64;
            Ok(())
        });
    }
}

/// Reads a `SIZE` value as `(Width, Height)`.
pub fn read_size(value: &Value) -> Option<(i64, i64)> {
    match value {
        Value::UserData(ud) => ud.borrow::<LuaSize>().ok().map(|s| (s.width, s.height)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// GRADIENT (`LuaGradientMap`, `LuaGradientMapFunc`, `CGradientMap`, `PaletteManager`)
// ---------------------------------------------------------------------------------------------

/// One gradient stop: `(position 0..=1, r 0..=1, g, b, a)` (`PaletteManager.ParseLuaStops`).
pub type GradientStop = (f32, f32, f32, f32, f32);

/// The 256×1 RGBA lookup table of a `CGradientMap` (`BuildLut`), one `[r, g, b, a]` per texel.
pub const LUT_ENTRIES: usize = 256;
pub const LUT_BYTES: usize = LUT_ENTRIES * 4;

/// A gradient map: the cached LUT plus the blend strength of the handle that made it
/// (`LuaGradientMap._gradientMap` + `BlendStrength`). The same value is what `GRADIENT:SetActive`
/// stores globally, because `CTexture` samples the LUT and the blend, never the handle.
#[derive(Clone)]
pub struct ActiveGradient {
    pub lut: Arc<[u8; LUT_BYTES]>,
    /// `Math.Clamp(blend, 0f, 1f)` (`LuaGradientMap.cs:51`): 0 = no effect, 1 = full replacement.
    pub blend: f32,
}

/// Process-wide active gradient map (`CTexture.ActiveGradientMapId` / `ActiveGradientMapBlend`,
/// `CTexture.cs:283-284`). Drawing code reads [`active_gradient`].
#[derive(Default)]
pub struct GradientState {
    active: RefCell<Option<Arc<ActiveGradient>>>,
}

impl GradientState {
    pub fn active(&self) -> Option<Arc<ActiveGradient>> {
        self.active.borrow().clone()
    }
    pub fn set_active(&self, gradient: Option<Arc<ActiveGradient>>) {
        *self.active.borrow_mut() = gradient;
    }
}

/// The gradient every texture draw must use (`CTexture.cs:1413`: it wins over a per-texture map).
pub fn active_gradient(world: &World) -> Option<Arc<ActiveGradient>> {
    world.state::<GradientState>().active()
}

/// The `GRADIENT` handle returned to Lua (`LuaGradientMap`).
struct GradientHandle {
    map: Arc<ActiveGradient>,
    /// `Dispose()` (`LuaGradientMap.cs:18-25`): the shared map stays cached, the handle goes inert.
    disposed: AtomicBool,
}

impl UserData for GradientHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("BlendStrength", |_, this| Ok(this.map.blend));
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("Dispose", |_, this, ()| {
            this.disposed.store(true, Ordering::Relaxed);
            Ok(())
        });
    }
}

/// The gradient held by a Lua `GRADIENT:Create` handle, or `None` for anything else/disposed.
pub fn gradient_from_value(value: &Value) -> Option<Arc<ActiveGradient>> {
    let Value::UserData(ud) = value else {
        return None;
    };
    let handle = ud.borrow::<GradientHandle>().ok()?;
    if handle.disposed.load(Ordering::Relaxed) {
        return None;
    }
    Some(handle.map.clone())
}

/// A live `GRADIENT` handle for a gradient map (`new LuaGradientMap(map, ...)` in C#).
pub fn gradient_value(lua: &Lua, map: Arc<ActiveGradient>) -> Result<Value> {
    let handle = GradientHandle {
        map,
        disposed: AtomicBool::new(false),
    };
    Ok(Value::UserData(lua.create_userdata(handle)?))
}

// ---------------------------------------------------------------------------------------------
// PaletteManager (`Lua/Classes/PaletteManager.cs`): the cache of gradient maps and the per-player
// palette slots. `character:SetPaletteGradient` and `CHARACTER:GetPlayerGradientMap` go through it.
// ---------------------------------------------------------------------------------------------

/// `PaletteManager`'s slot count (`new PaletteGradientEntry?[5]`).
pub const PALETTE_SLOTS: usize = 5;

#[derive(Default)]
pub struct PaletteState {
    cache: RefCell<HashMap<String, Arc<ActiveGradient>>>,
    slots: RefCell<[Option<Arc<ActiveGradient>>; PALETTE_SLOTS]>,
}

/// `PaletteManager.BuildCacheKey` (`PaletteManager.cs:51-64`): `blend:2dp|pos%:2dp;r;g;b[;a]|...`, the
/// channels as bytes (`Math.Round`, ties to even) and the alpha only when it is below 0.999.
pub fn palette_cache_key(stops: &[GradientStop], blend: f32) -> String {
    let byte = |v: f32| (v * 255.0).round_ties_even() as i64;
    let mut key = format!("{blend:.2}");
    for &(pos, r, g, b, a) in stops {
        key.push_str(&format!(
            "|{:.2};{};{};{}",
            pos * 100.0,
            byte(r),
            byte(g),
            byte(b)
        ));
        if a < 0.999 {
            key.push_str(&format!(";{}", byte(a)));
        }
    }
    key
}

/// `PaletteManager.GetOrCreate` (`PaletteManager.cs:70-79`): the cached map for these stops and blend,
/// created on first use. Fewer than two stops give `None` (the blend is clamped like the C# entry).
pub fn palette_entry(
    world: &World,
    stops: &[GradientStop],
    blend: f32,
) -> Option<Arc<ActiveGradient>> {
    let key = palette_cache_key(stops, blend);
    let state = world.state::<PaletteState>();
    let cached = state.cache.borrow().get(&key).cloned();
    if cached.is_some() {
        return cached;
    }
    if stops.len() < 2 {
        return None;
    }
    let entry = Arc::new(ActiveGradient {
        lut: build_lut(stops),
        blend: blend.clamp(0.0, 1.0),
    });
    state.cache.borrow_mut().insert(key, entry.clone());
    Some(entry)
}

/// `PaletteManager.SetSlot`: out-of-range spots are ignored.
pub fn set_palette_slot(world: &World, spot: usize, entry: Option<Arc<ActiveGradient>>) {
    if let Some(slot) = world
        .state::<PaletteState>()
        .slots
        .borrow_mut()
        .get_mut(spot)
    {
        *slot = entry;
    }
}

/// `PaletteManager.GetEffectivePalette` (`PaletteManager.cs:88-99`) for a player spot. Virtual-slot
/// mounts (`CVirtualSlotManager.GetMount`) are not on the Pocket side yet, so a spot reads its own slot.
pub fn effective_palette(world: &World, spot: usize) -> Option<Arc<ActiveGradient>> {
    world
        .state::<PaletteState>()
        .slots
        .borrow()
        .get(spot)
        .cloned()
        .flatten()
}

/// `PaletteManager.ParseLuaStops` (`PaletteManager.cs:33-45`): tables of
/// `{ position, r, g, b [, a] }` with the channels in 0..=255.
pub fn parse_stops(stops: &Table) -> Result<Vec<GradientStop>> {
    let mut list = Vec::new();
    for pair in stops.pairs::<Value, Value>() {
        let Ok((_, row)) = pair else { continue };
        let Value::Table(row) = row else { continue };
        let get = |key: i32| -> Result<Option<f64>> { row.get::<Option<f64>>(key) };
        // missing elements read as 0 (`Convert.ToSingle(null)`), a missing alpha as 1
        let pos = get(1)?.unwrap_or(0.0) as f32;
        let r = get(2)?.unwrap_or(0.0) as f32 / 255.0;
        let g = get(3)?.unwrap_or(0.0) as f32 / 255.0;
        let b = get(4)?.unwrap_or(0.0) as f32 / 255.0;
        let a = match get(5)? {
            Some(a) => a as f32 / 255.0,
            None => 1.0,
        };
        list.push((pos, r, g, b, a));
    }
    Ok(list)
}

/// `CGradientMap.BuildLut` (`CGradientMap.cs:36-93`): stops sorted by position, 256 texels with
/// `t = i / 255` and linear interpolation between the surrounding stops.
pub fn build_lut(stops: &[GradientStop]) -> Arc<[u8; LUT_BYTES]> {
    let mut sorted: Vec<GradientStop> = stops.to_vec();
    sorted.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut px = [0u8; LUT_BYTES];
    for i in 0..LUT_ENTRIES {
        let t = i as f32 / (LUT_ENTRIES - 1) as f32;
        let mut lo = 0;
        for (s, stop) in sorted
            .iter()
            .enumerate()
            .take(sorted.len().saturating_sub(1))
        {
            if t >= stop.0 {
                lo = s;
            } else {
                break;
            }
        }
        let hi = (lo + 1).min(sorted.len().saturating_sub(1));
        let span = sorted[hi].0 - sorted[lo].0;
        let f = if span < 1e-7 {
            0.0
        } else {
            (t - sorted[lo].0) / span
        };
        let o = i * 4;
        for c in 0..4 {
            let from = match c {
                0 => sorted[lo].1,
                1 => sorted[lo].2,
                2 => sorted[lo].3,
                _ => sorted[lo].4,
            };
            let to = match c {
                0 => sorted[hi].1,
                1 => sorted[hi].2,
                2 => sorted[hi].3,
                _ => sorted[hi].4,
            };
            px[o + c] = clamp01_byte(from + (to - from) * f);
        }
    }
    Arc::new(px)
}

/// `CGradientMap.Clamp01`: `(byte)Math.Clamp((int)(v * 255f + 0.5f), 0, 255)`.
fn clamp01_byte(v: f32) -> u8 {
    ((v * 255.0 + 0.5) as i32).clamp(0, 255) as u8
}

/// `CGradientMap.MapRgba` (`CGradientMap.cs:46-70`): recolours straight-alpha RGBA pixels in
/// place — luminance samples the LUT (linear filtering, clamped), the sample is mixed over the
/// pixel by `blend`, and the alpha is multiplied by the sampled alpha. Drawing code applies this
/// to a decoded texture when a gradient is active.
pub fn map_rgba(lut: &[u8], blend: f32, rgba: &mut [u8]) {
    if lut.len() < LUT_BYTES || blend <= 0.0 || blend.is_nan() {
        return;
    }
    let blend = blend.min(1.0);
    for o in (0..rgba.len().saturating_sub(3)).step_by(4) {
        let a = rgba[o + 3];
        if a == 0 {
            continue;
        }
        let (r, g, b) = (rgba[o] as f32, rgba[o + 1] as f32, rgba[o + 2] as f32);
        let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        let x = luma * 256.0 - 0.5;
        let i0f = x.floor();
        let f = x - i0f;
        let i0 = (i0f as i32).clamp(0, 255) as usize * 4;
        let i1 = (i0f as i32 + 1).clamp(0, 255) as usize * 4;
        let sample = |c: usize| lut[i0 + c] as f32 + (lut[i1 + c] as f32 - lut[i0 + c] as f32) * f;
        rgba[o] = to_byte(r + (sample(0) - r) * blend);
        rgba[o + 1] = to_byte(g + (sample(1) - g) * blend);
        rgba[o + 2] = to_byte(b + (sample(2) - b) * blend);
        rgba[o + 3] = to_byte(a as f32 * sample(3) / 255.0);
    }
}

/// `CGradientMap.ToByte`: `(byte)Math.Clamp((int)(v + 0.5f), 0, 255)`.
fn to_byte(v: f32) -> u8 {
    ((v + 0.5) as i32).clamp(0, 255) as u8
}

// ---------------------------------------------------------------------------------------------
// install
// ---------------------------------------------------------------------------------------------

/// Nothing in these three API groups is left as a no-op.
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let color = lua.create_table()?;
    color.set(
        "CreateColorFromRGBA",
        lua.create_function(
            |lua, (_this, r, g, b, a): (Value, f64, f64, f64, Option<f64>)| {
                color_value(
                    lua,
                    LuaColor::new(
                        channel(r),
                        channel(g),
                        channel(b),
                        channel(a.unwrap_or(255.0)),
                    ),
                )
            },
        )?,
    )?;
    color.set(
        "CreateColorFromARGB",
        lua.create_function(|lua, (_this, a, r, g, b): (Value, f64, f64, f64, f64)| {
            color_value(
                lua,
                LuaColor::new(channel(r), channel(g), channel(b), channel(a)),
            )
        })?,
    )?;
    color.set(
        "CreateColorFromHex",
        lua.create_function(|lua, (_this, value): (Value, Option<String>)| {
            color_value(lua, parse_hex_color(value.as_deref().unwrap_or("")))
        })?,
    )?;
    lua.globals().set("COLOR", color)?;

    let size = lua.create_table()?;
    size.set(
        "CreateSize",
        lua.create_function(|lua, (_this, width, height): (Value, f64, f64)| {
            let size = LuaSize {
                width: width.round() as i64,
                height: height.round() as i64,
            };
            Ok(Value::UserData(lua.create_userdata(size)?))
        })?,
    )?;
    lua.globals().set("SIZE", size)?;

    let gradient = lua.create_table()?;
    gradient.set(
        "Create",
        lua.create_function(|lua, (_this, stops, blend): (Value, Table, Option<f64>)| {
            let list = parse_stops(&stops)?;
            if list.len() < 2 {
                // LuaGradientMap.cs:47-48
                return Err(mlua::Error::RuntimeError(
                    "GRADIENT:Create requires at least 2 colour stops.".into(),
                ));
            }
            let map = ActiveGradient {
                lut: build_lut(&list),
                blend: (blend.unwrap_or(1.0) as f32).clamp(0.0, 1.0),
            };
            gradient_value(lua, Arc::new(map))
        })?,
    )?;
    let c = ctx.clone();
    gradient.set(
        "SetActive",
        lua.create_function(move |_, (_this, value): (Value, Value)| {
            if let Value::UserData(ud) = &value {
                if ud.is::<GradientHandle>() {
                    c.world()
                        .state::<GradientState>()
                        .set_active(gradient_from_value(&value));
                }
            }
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    gradient.set(
        "ClearActive",
        lua.create_function(move |_, _this: Value| {
            c.world().state::<GradientState>().set_active(None);
            Ok(())
        })?,
    )?;
    lua.globals().set("GRADIENT", gradient)?;
    Ok(())
}
