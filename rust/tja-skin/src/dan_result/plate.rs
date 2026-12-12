use super::*;

/// `Modules/ROActivities/danplate`: one authored frame per DANTICK, the
/// DANTICKCOLOR tint, and the pagoda's diagonal rainbow with glitter.
#[derive(Debug)]
pub(crate) struct DanPlate {
    back: Vec<Option<Texture>>,
    front: Vec<Option<Texture>>,
    ramp: Vec<Option<Texture>>,
    sparkle: Option<Texture>,
    layout: Value,
    animation: Value,
    /// `Modules/Lib/Config/Rainbow/{layout,animation}.json`: the glitter's
    /// life, scale, initial rotation and spin, which danplate leaves to the
    /// library defaults (`Rainbow.glitter`).
    rainbow_layout: Value,
    rainbow_animation: Value,
    /// `rainbow_t` of danplate/Script.lua (seconds, advanced per drawn frame).
    rainbow_t: std::cell::Cell<f64>,
    last_ms: std::cell::Cell<Option<f64>>,
    glitter: std::cell::RefCell<Vec<DanGlitter>>,
    /// Spawn accumulator per glitter box, like `state.acc`.
    glitter_acc: std::cell::RefCell<[f64; 4]>,
}

/// `Modules/Lib/Config/Rainbow/{layout,animation}.json`: the glitter values
/// danplate's own config leaves out (`Rainbow.glitter`'s library defaults).
pub(crate) fn rainbow_configs(skin: &Path) -> (Value, Value) {
    let lib = skin.join("Modules/Lib/Config/Rainbow");
    (
        texture::skin_json(&lib.join("layout.json")).unwrap_or(Value::Null),
        texture::skin_json(&lib.join("animation.json")).unwrap_or(Value::Null),
    )
}

impl DanPlate {
    pub(crate) fn load(skin: &Path) -> Option<Self> {
        let module = skin.join("Modules/ROActivities/danplate");
        let art = module.join("Textures");
        let layout = texture::skin_json(&module.join("Config/layout.json")).unwrap_or(Value::Null);
        let animation =
            texture::skin_json(&module.join("Config/animation.json")).unwrap_or(Value::Null);
        let (rainbow_layout, rainbow_animation) = rainbow_configs(skin);
        let frames = json_i64(&layout, "frame_count", 6).clamp(1, 64) as usize;
        let back = (0..frames)
            .map(|index| path_texture(&art, &format!("back_{index}.png")))
            .collect::<Vec<_>>();
        let front = (0..frames)
            .map(|index| path_texture(&art, &format!("plates_{index}.png")))
            .collect::<Vec<_>>();
        let ramp = (0..frames)
            .map(|index| path_texture(&art, &format!("plates_{index}_ramp.png")))
            .collect::<Vec<_>>();
        if back.iter().all(Option::is_none) || front.iter().all(Option::is_none) {
            return None;
        }
        Some(Self {
            back,
            front,
            ramp,
            sparkle: path_texture(&art, "sparkle.png"),
            layout,
            animation,
            rainbow_layout,
            rainbow_animation,
            rainbow_t: std::cell::Cell::new(0.0),
            last_ms: std::cell::Cell::new(None),
            glitter: std::cell::RefCell::new(Vec::new()),
            glitter_acc: std::cell::RefCell::new([0.0; 4]),
        })
    }

    /// The plain plate frame 0 with a white tick colour, for callers that have
    /// no DANTICK of their own yet (song select, gameplay certificate).
    #[allow(dead_code)]
    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        (cx, cy): (f32, f32),
        title: &str,
        font: Option<&mut GlyphFont>,
    ) {
        self.draw_styled(
            frame,
            gs,
            (cx, cy),
            title,
            font,
            0,
            tja_core::DanTickColor::WHITE,
            false,
            0.0,
            1.0,
        );
    }

    /// `danplate/Script.lua` draw(x, y, opacity, danTick, r, g, b, titleText).
    /// `tick_color` is the chart's DANTICKCOLOR (0x00RRGGBB), `rainbow` the
    /// shared `danplate_style == "rainbow"` that replaces the tint with the
    /// diagonal rainbow, and `now_ms` the animation clock for it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_styled(
        &self,
        frame: &mut Frame,
        gs: f32,
        (cx, cy): (f32, f32),
        title: &str,
        font: Option<&mut GlyphFont>,
        tick: i32,
        tick_color: tja_core::DanTickColor,
        rainbow: bool,
        now_ms: f64,
        opacity: f32,
    ) {
        let frames = self.front.len().max(1);
        let tick = tick.rem_euclid(frames as i32) as usize;
        let opacity = opacity.clamp(0.0, 1.0);
        if opacity <= 0.0 {
            return;
        }
        let back = self.back.get(tick).and_then(Option::as_ref);
        let front = self.front.get(tick).and_then(Option::as_ref);
        let Some(size_source) = back.or(front) else {
            return;
        };
        let w = size_source.width as f32 * gs;
        let h = size_source.height as f32 * gs;
        // CTexture's centre anchor backs off half the *integer* source size,
        // then the whole position truncates (t2DDraw casts to int).
        let left = cx * gs - (size_source.width / 2) as f32 * gs;
        let top = cy * gs - (size_source.height / 2) as f32 * gs;
        if let Some(back) = back {
            back.blit_with_opacity(
                frame,
                0,
                0,
                back.width,
                back.height,
                left,
                top,
                w,
                h,
                opacity,
            );
        }
        if let Some(front) = front {
            let ramp = self.ramp.get(tick).and_then(Option::as_ref);
            match ramp.filter(|_| rainbow) {
                Some(ramp) => {
                    self.draw_rainbow(frame, front, ramp, left, top, w, h, opacity, now_ms)
                }
                None => front.blit_tinted_with_opacity(
                    frame,
                    0,
                    0,
                    front.width,
                    front.height,
                    left,
                    top,
                    w,
                    h,
                    opacity,
                    tick_color.rgb(),
                ),
            }
        }
        let Some(font) = font else { return };
        if !title.is_empty() {
            let offset_x = json_f64(&self.layout, "title_offset_x", 6.0) as f32;
            let offset_y = json_f64(&self.layout, "title_offset_y", 0.0) as f32;
            draw_vertical_title(
                frame,
                font,
                title,
                (cx + offset_x) * gs,
                (cy + offset_y) * gs,
                json_f64(&self.layout, "title_font_size", 67.0) as f32,
                json_f64(&self.layout, "title_max_height", 300.0) as f32,
                gs,
                opacity,
            );
        }
    }

    /// The foreground blacked out, its ramp coloured through a running
    /// diagonal rainbow, then the frame's glitter (`drawRainbowPlate`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_rainbow(
        &self,
        frame: &mut Frame,
        plate: &Texture,
        ramp: &Texture,
        left: f32,
        top: f32,
        w: f32,
        h: f32,
        opacity: f32,
        now_ms: f64,
    ) {
        let dt = self.rainbow_step(now_ms);
        plate.blit_tinted_with_opacity(
            frame,
            0,
            0,
            plate.width,
            plate.height,
            left,
            top,
            w,
            h,
            opacity,
            0x0000_0000,
        );
        let phase = self.rainbow_phase();
        draw_ramp_gradient(frame, ramp, left, top, w, h, opacity, phase, &self.layout);
        let boxes = self.layout["glitter"]["boxes"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let glitter_size = json_f64(&self.layout["glitter"], "size", 0.8);
        let glitter_max = json_i64(&self.layout["glitter"], "max", 7).max(0) as usize;
        let gold_opacity = json_f64(&self.layout["glitter"], "opacity", 1.0) as f32 * opacity;
        let rate = json_f64(&self.animation["glitter"], "rate", 4.0);
        for (index, box_value) in boxes.iter().take(4).enumerate() {
            let Some(rect) = box_value.as_array().filter(|values| values.len() >= 4) else {
                continue;
            };
            let rx = rect[0].as_f64().unwrap_or(0.0) as f32 * (w / plate.width as f32);
            let ry = rect[1].as_f64().unwrap_or(0.0) as f32 * (h / plate.height as f32);
            let rw = rect[2].as_f64().unwrap_or(0.0) as f32 * (w / plate.width as f32);
            let rh = rect[3].as_f64().unwrap_or(0.0) as f32 * (h / plate.height as f32);
            self.glitter_box(
                frame,
                index,
                left + rx,
                top + ry,
                rw,
                rh,
                dt,
                rate,
                glitter_max,
                glitter_size,
                gold_opacity,
            );
        }
    }

    pub(crate) fn rainbow_step(&self, now_ms: f64) -> f64 {
        let last = self.last_ms.get();
        let dt = last.map_or(0.0, |previous| {
            ((now_ms - previous) / 1000.0).clamp(0.0, 0.1)
        });
        self.last_ms.set(Some(now_ms));
        let t = self.rainbow_t.get() + dt;
        self.rainbow_t.set(t);
        dt
    }

    pub(crate) fn rainbow_phase(&self) -> f64 {
        let speed = json_f64(&self.animation["rainbow"], "speed", 0.35);
        let steps = json_i64(&self.animation["rainbow"], "steps", 48).max(1) as f64;
        let step = ((self.rainbow_t.get() * speed).rem_euclid(1.0) * steps).floor();
        step / steps
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn glitter_box(
        &self,
        frame: &mut Frame,
        index: usize,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        dt: f64,
        rate: f64,
        max: usize,
        size: f64,
        opacity: f32,
    ) {
        let Some(sparkle) = &self.sparkle else { return };
        let mut list = self.glitter.borrow_mut();
        let start = index * max;
        while list.len() < (index + 1) * max {
            list.push(DanGlitter {
                u: 0.0,
                v: 0.0,
                age: f64::MAX,
                life: 1.0,
                scale: 0.0,
                rot: 0.0,
                spin: 0.0,
            });
        }
        // The Lua keeps one list per box, so retire only this box's entries.
        let mut alive = Vec::with_capacity(max);
        for particle in list[start..(index + 1) * max].iter_mut() {
            particle.age += dt;
            if particle.age < particle.life {
                alive.push(*particle);
            }
        }
        // `state.acc = min(Glitter.burst_max, state.acc + rate * dt)`.
        let burst_max = json_f64(&self.rainbow_animation["glitter"], "burst_max", 3.0).max(1.0);
        let mut acc = (self.glitter_acc.borrow_mut()[index] + rate * dt).min(burst_max);
        while acc >= 1.0 && alive.len() < max {
            acc -= 1.0;
            // Deterministic hashes stand in for Unity's random: the module
            // never replays a frame, so only the pace has to match.
            let n = (index as f64 + 1.0) * (alive.len() as f64 + 1.0) + acc;
            alive.push(glitter_particle(
                n,
                &self.rainbow_layout,
                &self.rainbow_animation,
            ));
        }
        self.glitter_acc.borrow_mut()[index] = acc;
        for particle in alive.iter() {
            let k = (std::f64::consts::PI * particle.age / particle.life.max(0.001)).sin();
            let scale = (size * particle.scale * k) as f32;
            if scale <= 0.0 {
                continue;
            }
            // SetRotation is counter-clockwise; the blit turns the other way.
            sparkle.blit_rotated_linear(
                frame,
                0,
                0,
                sparkle.width,
                sparkle.height,
                x + (particle.u * w as f64) as f32,
                y + (particle.v * h as f64) as f32,
                sparkle.width as f32 * scale,
                sparkle.height as f32 * scale,
                -((particle.rot + particle.spin * particle.age) as f32),
                (opacity as f64 * k) as f32,
                None,
                BlendMode::Add,
            );
        }
        list[start..(index + 1) * max].copy_from_slice(&alive[..alive.len().min(max)]);
        for slot in list[start + alive.len().min(max)..(index + 1) * max].iter_mut() {
            slot.age = f64::MAX;
            slot.life = 1.0;
        }
    }
}

/// `Font:GetVerticalText`: one cell per character (ink + 25 px padding each
/// side, 25 below), stacked at the ink line height, the block squashed into
/// `max_height` on Y alone and centred on `(cx, cy)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_vertical_title(
    frame: &mut Frame,
    font: &mut GlyphFont,
    title: &str,
    cx: f32,
    cy: f32,
    size_points: f32,
    max_height: f32,
    gs: f32,
    opacity: f32,
) {
    let size = open_taiko_text_size(size_points) * gs;
    let chars: Vec<char> = title.chars().collect();
    if chars.is_empty() {
        return;
    }
    let step = font.body_height(size).ceil().max(1.0);
    let height = step * chars.len() as f32;
    let squash = if max_height > 0.0 && height > max_height * gs {
        max_height * gs / height
    } else {
        1.0
    };
    let width = chars
        .iter()
        .map(|ch| font.measure_text(&ch.to_string(), size) + 50.0 * gs)
        .fold(0.0f32, f32::max)
        .ceil();
    let left = cx - (width / gs / 2.0).floor() * gs;
    let top = cy - (height / gs / 2.0).floor() * gs * squash;
    if squash >= 0.999 {
        let mut utf8 = [0; 4];
        for (index, ch) in chars.iter().enumerate() {
            let label = ch.encode_utf8(&mut utf8);
            let cell = font.measure_text(label, size) + 50.0 * gs;
            // danplate.lua binds the plate title to `TEXT:Create` (whole-string
            // texture), so it takes the string path.
            font.draw_string_texture_text_scaled(
                frame,
                label,
                left + (width - cell) / 2.0 + 25.0 * gs,
                top + index as f32 * step,
                size,
                1.0,
                with_alpha(0xFFFF_FFFF, opacity),
                0xFF00_0000,
                open_taiko_outline_radius(size).max(1.0),
            );
        }
        return;
    }
    // A squashed block is composed first, then scaled on Y only.
    let block_height = height.ceil() as usize;
    let block_width = width.ceil() as usize;
    if block_height == 0 || block_width == 0 || block_width > 1024 || block_height > 2048 {
        return;
    }
    let mut scratch = vec![0u32; block_width * block_height];
    {
        let mut surface = Frame::new(&mut scratch, block_width, block_height);
        let mut utf8 = [0; 4];
        for (index, ch) in chars.iter().enumerate() {
            let label = ch.encode_utf8(&mut utf8);
            let cell = font.measure_text(label, size) + 50.0 * gs;
            font.draw_string_texture_text_scaled(
                &mut surface,
                label,
                (block_width as f32 - cell) / 2.0 + 25.0 * gs,
                index as f32 * step,
                size,
                1.0,
                0xFFFF_FFFF,
                0xFF00_0000,
                open_taiko_outline_radius(size).max(1.0),
            );
        }
    }
    let texture = Texture::from_argb(block_width, block_height, scratch);
    texture.blit_with_opacity(
        frame,
        0,
        0,
        block_width,
        block_height,
        left,
        top,
        block_width as f32,
        block_height as f32 * squash,
        opacity,
    );
}

/// A pixel-writing layer on a GPU frame: rasterize it into a CPU scratch
/// surface and record the result as one premultiplied sprite. `Frame` stores
/// premultiplied ARGB, and the GPU composites this texture the same way, so
/// the layer's own blending is unchanged and only the final composite is
/// quantised once more.
pub(crate) fn record_pixel_layer(frame: &mut Frame, scratch: &[u32], width: usize, height: usize) {
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0, 0);
    for yy in 0..height {
        let row = &scratch[yy * width..(yy + 1) * width];
        if let Some(first) = row.iter().position(|pixel| *pixel != 0) {
            let last = row.iter().rposition(|pixel| *pixel != 0).unwrap_or(first);
            min_x = min_x.min(first);
            max_x = max_x.max(last + 1);
            min_y = min_y.min(yy);
            max_y = yy + 1;
        }
    }
    if min_x >= max_x || min_y >= max_y {
        return;
    }
    let (w, h) = (max_x - min_x, max_y - min_y);
    let mut pixels = Vec::with_capacity(w * h);
    for yy in min_y..max_y {
        pixels.extend_from_slice(&scratch[yy * width + min_x..yy * width + max_x]);
    }
    let texture = Texture::from_argb(w, h, pixels);
    frame.record_sprite(
        texture,
        [0.0, 0.0, w as f32, h as f32],
        GpuSpriteDst {
            center_x: min_x as f32 + w as f32 / 2.0,
            center_y: min_y as f32 + h as f32 / 2.0,
            width: w as f32,
            height: h as f32,
            rotation_degrees: 0.0,
            flip_x: false,
        },
        1.0,
        None,
        BlendMode::Normal,
        GpuFilter::Nearest,
        true,
    );
}

/// The rainbow's gradient map over the plate's ramp: `luma` of the ramp texel
/// picks a hue stop along the plate's diagonal (CTexture's gradient shader).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_ramp_gradient(
    frame: &mut Frame,
    ramp: &Texture,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    opacity: f32,
    phase: f64,
    layout: &Value,
) {
    if frame.is_gpu() && !frame.rasterizes() {
        let (width, height) = (frame.width, frame.height);
        let (origin_x, origin_y) = (frame.origin_x, frame.origin_y);
        let mut scratch = vec![0u32; width * height];
        {
            let mut cpu = Frame::new_viewport(&mut scratch, width, height, origin_x, origin_y);
            draw_ramp_gradient(&mut cpu, ramp, left, top, w, h, opacity, phase, layout);
        }
        record_pixel_layer(frame, &scratch, width, height);
        return;
    }
    let cycles = json_f64(&layout["rainbow"], "cycles", 1.5);
    let stops = json_i64(&layout["rainbow"], "stops", 18).clamp(1, 256);
    let saturation = json_f64(&layout["rainbow"], "saturation", 0.7);
    if ramp.width == 0 || ramp.height == 0 || w <= 0.0 || h <= 0.0 {
        return;
    }
    let origin_x = frame.origin_x;
    let origin_y = frame.origin_y;
    let x0 = (left - origin_x).max(0.0) as usize;
    let y0 = (top - origin_y).max(0.0) as usize;
    let x1 = ((left - origin_x) + w).min(frame.width as f32) as usize;
    let y1 = ((top - origin_y) + h).min(frame.height as f32) as usize;
    let map = |pos: f64| -> (u8, u8, u8) {
        let stop = pos.clamp(0.0, 1.0) * stops as f64;
        let index = stop.floor() as i64;
        let frac = stop - index as f64;
        let at = |i: i64| -> (f64, f64, f64) {
            let i = i.clamp(0, stops);
            let pos = i as f64 / stops as f64;
            let phase_pos = (pos * cycles + phase).rem_euclid(1.0);
            hsv_to_rgb(phase_pos, saturation, 1.0)
        };
        let a = at(index);
        let b = at(index + 1);
        let lerp = |a: f64, b: f64| (a + (b - a) * frac) * 255.0 + 0.5;
        (
            lerp(a.0, b.0) as u8,
            lerp(a.1, b.1) as u8,
            lerp(a.2, b.2) as u8,
        )
    };
    for y in y0..y1 {
        let sy = (((y as f32 + 0.5 - (top - origin_y)) / h) * ramp.height as f32) as usize;
        let sy = sy.min(ramp.height - 1);
        for x in x0..x1 {
            let sx = (((x as f32 + 0.5 - (left - origin_x)) / w) * ramp.width as f32) as usize;
            let sx = sx.min(ramp.width - 1);
            let texel = ramp.pixels[sy * ramp.width + sx];
            let alpha = (texel >> 24) as f32 / 255.0 * opacity;
            if alpha <= 0.0 {
                continue;
            }
            let luma = (0.299 * ((texel >> 16) & 0xFF) as f64
                + 0.587 * ((texel >> 8) & 0xFF) as f64
                + 0.114 * (texel & 0xFF) as f64)
                / 255.0;
            let (r, g, b) = map(luma);
            let pixel = &mut frame.pixels[y * frame.width + x];
            *pixel = tja_render::blend_colors(*pixel, r as u32, g as u32, b as u32, alpha);
        }
    }
}

/// `Color.hsvToRgb` (h, s, v all 0..1).
pub(crate) fn hsv_to_rgb(h: f64, s: f64, v: f64) -> (f64, f64, f64) {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor();
    let f = h - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i as i32 % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

pub(crate) fn json_i64(value: &Value, key: &str, default: i64) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(default)
}

pub(crate) fn json_f64(value: &Value, key: &str, default: f64) -> f64 {
    value.get(key).and_then(Value::as_f64).unwrap_or(default)
}

pub(crate) fn json_pair(value: &Value, key: &str, default: (f64, f64)) -> (f64, f64) {
    value
        .get(key)
        .and_then(Value::as_array)
        .filter(|values| values.len() >= 2)
        .map_or(default, |values| {
            (
                values[0].as_f64().unwrap_or(default.0),
                values[1].as_f64().unwrap_or(default.1),
            )
        })
}

pub(crate) fn json_rect(value: &Value, key: &str, default: [f64; 4]) -> [f64; 4] {
    value
        .get(key)
        .and_then(Value::as_array)
        .filter(|values| values.len() >= 4)
        .map_or(default, |values| {
            [
                values[0].as_f64().unwrap_or(default[0]),
                values[1].as_f64().unwrap_or(default[1]),
                values[2].as_f64().unwrap_or(default[2]),
                values[3].as_f64().unwrap_or(default[3]),
            ]
        })
}

/// OpenTaiko's Lua colour conversion, shared with the other ROActivity
/// renderers (`dan_result::color` is the same function with a fallback).
///
/// `Config.color` hands `[r, g, b(, a)]` bytes to `COLOR:CreateColorFromRGBA`,
/// which stores them in `LuaColor`; every draw then passes `c / 255f` to the
/// shader, which multiplies and lets the 8-bit framebuffer round once.  The
/// float round trip is reproduced here (each channel is `c / 255f * 255f`
/// truncated), so a caller can hand a 0..255 byte through the same path.
pub fn lua_color_channel(channel: u8) -> u8 {
    ((channel as f32 / 255.0 * 255.0) as u32).min(255) as u8
}

/// `[r, g, b]` / `[r, g, b, a]` JSON colours (or a `"RRGGBB"` string) as
/// 0xAARRGGBB, each channel through [`lua_color_channel`].
pub fn lua_color(value: &Value) -> Option<u32> {
    if let Some(text) = value.as_str() {
        let text = text.trim().trim_start_matches('#');
        if text.len() >= 6 {
            if let Ok(rgb) = u32::from_str_radix(&text[..6], 16) {
                return Some(0xFF00_0000 | rgb);
            }
        }
        return None;
    }
    let values = value.as_array()?;
    if values.len() < 3 {
        return None;
    }
    let byte = |value: Option<&Value>, default: u8| {
        lua_color_channel(value.and_then(Value::as_u64).unwrap_or(default as u64) as u8)
    };
    let alpha = byte(values.get(3), 255);
    let r = byte(values.first(), 255);
    let g = byte(values.get(1), 255);
    let b = byte(values.get(2), 255);
    Some((alpha as u32) << 24 | (r as u32) << 16 | (g as u32) << 8 | b as u32)
}

pub(crate) fn color(value: &Value, default: u32) -> u32 {
    lua_color(value).unwrap_or(default)
}

/// layout.json colours are either [r,g,b,a] arrays or "RRGGBB" strings.
pub(crate) fn color_value(value: &Value, default: u32) -> u32 {
    color(value, default)
}

/// results_dan's `put`: a texture centred on (x, y), scaled and rotated,
/// optionally tinted, with an OpenTaiko blend mode.
#[allow(clippy::too_many_arguments)]
pub(crate) fn put_sprite(
    frame: &mut Frame,
    sprite: &Texture,
    x: f32,
    y: f32,
    scale: f32,
    opacity: f32,
    angle: f32,
    tint: Option<u32>,
    blend: BlendMode,
) {
    if !scale.is_finite() || scale <= 0.0 || !opacity.is_finite() || opacity <= 0.0 {
        return;
    }
    sprite.blit_rotated_linear(
        frame,
        0,
        0,
        sprite.width,
        sprite.height,
        x,
        y,
        sprite.width as f32 * scale,
        sprite.height as f32 * scale,
        // SetRotation is counter-clockwise on screen; the blit turns the other way.
        -angle,
        opacity.clamp(0.0, 1.0),
        tint,
        blend,
    );
}

/// `burst` from results_dan: a flare pops and glitters fly out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_burst(
    frame: &mut Frame,
    flare: Option<&Texture>,
    glitter: Option<&Texture>,
    x: f32,
    y: f32,
    since_ms: f64,
    opacity: f32,
    seed: f64,
    size: f32,
    tint: u32,
    animation: &Value,
) {
    if since_ms < 0.0 {
        return;
    }
    let flare_ms = json_f64(animation, "flare_ms", 420.0);
    let f = since_ms / flare_ms;
    if f < 1.0 {
        if let Some(texture) = flare {
            let scale =
                json_f64(animation, "flare_scale", 2.6) as f32 * size * pop_scale(f, 1.25) as f32;
            put_sprite(
                frame,
                texture,
                x,
                y,
                scale,
                (1.0 - f * f) as f32 * opacity,
                (f * 45.0) as f32,
                None,
                BlendMode::Add,
            );
        }
    }
    let burst_ms = json_f64(animation, "burst_ms", 560.0);
    if since_ms > burst_ms {
        return;
    }
    let Some(texture) = glitter else { return };
    let k = since_ms / burst_ms;
    let from = json_f64(animation, "burst_from_px", 70.0);
    let to = json_f64(animation, "burst_to_px", 250.0);
    let radius = (from + (to - from) * ease_out(k)) * size as f64;
    let count = json_i64(animation, "burst_count", 10).clamp(1, 64);
    for index in 0..count {
        let angle = index as f64 / count as f64 * std::f64::consts::TAU + seed;
        put_sprite(
            frame,
            texture,
            x + (angle.cos() * radius) as f32,
            y + (angle.sin() * radius * 0.85) as f32,
            (1.3 - 0.7 * k) as f32 * size,
            ((1.0 - k * k) * opacity as f64) as f32,
            (k * 90.0 + index as f64 * 37.0) as f32,
            Some(tint),
            BlendMode::Normal,
        );
    }
}

/// `twinkles` from results_dan: glitters blink round (x, y) forever.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_twinkles(
    frame: &mut Frame,
    glitter: Option<&Texture>,
    x: f32,
    y: f32,
    since_ms: f64,
    count: i64,
    radius_min: f64,
    radius_range: f64,
    scale: f32,
    opacity: f32,
    seed: f64,
    tint: u32,
    animation: &Value,
) {
    let Some(texture) = glitter else { return };
    let rate = json_f64(animation, "twinkle_rate_per_ms", 0.0016);
    let count = count.clamp(1, 64);
    for index in 1..=count {
        let cycle = since_ms * rate + index as f64 / count as f64;
        let n = cycle.floor();
        let u = cycle - n;
        let s = (index as f64 * 7.13 + n * 3.71 + seed).rem_euclid(1.0);
        let angle = s * std::f64::consts::TAU;
        let radius = radius_min + radius_range * ((s * 9.37 + index as f64 * 0.29).rem_euclid(1.0));
        let glow = (u * std::f64::consts::PI).sin();
        put_sprite(
            frame,
            texture,
            x + (angle.cos() * radius) as f32,
            y + (angle.sin() * radius) as f32,
            scale * glow as f32,
            glow as f32 * opacity,
            (u * 90.0) as f32,
            Some(tint),
            BlendMode::Normal,
        );
    }
}

pub(crate) fn path_texture(root: &Path, name: &str) -> Option<Texture> {
    texture::from_file(&root.join(name)).ok()
}

/// CTexture's centre anchor: back off half the *integer* source size, cast the
/// top-left to int (t2DDraw), and rotate about that quad's centre.
pub(crate) fn pc_sprite_center(
    cx: f32,
    cy: f32,
    w: usize,
    h: usize,
    sx: f32,
    sy: f32,
) -> (f32, f32) {
    let left = (cx - (w / 2) as f32 * sx) as i32 as f32;
    let top = (cy - (h / 2) as f32 * sy) as i32 as f32;
    (left + w as f32 * sx / 2.0, top + h as f32 * sy / 2.0)
}

/// `buildJudgeWords`: each judge frame pasted into a canvas with `padding`
/// clear pixels round it, the rows outside the cell cut so a turned sticker
/// never shows a neighbour's cells.  Returns the canvases and the cell height.
pub(crate) fn build_judge_words(
    sheet: Option<&Texture>,
    frames: usize,
    padding: usize,
) -> (Vec<Option<Texture>>, usize) {
    let Some(sheet) = sheet else {
        return (Vec::new(), 0);
    };
    let cw = sheet.width;
    let ch = sheet.height / frames.max(1);
    if cw == 0 || ch == 0 {
        return (Vec::new(), 0);
    }
    let w = cw + 2 * padding;
    let h = ch + 2 * padding;
    let mut words = Vec::with_capacity(frames);
    for frame in 0..frames {
        let mut pixels = vec![0u32; w * h];
        for y in padding..padding + ch {
            let source_y = y - padding + frame * ch;
            if source_y >= sheet.height {
                continue;
            }
            let row = source_y * sheet.width;
            for x in padding..padding + cw {
                let source_x = x - padding;
                let texel = sheet.pixels[row + source_x];
                // The padding columns are the sheet's own clear border; keep
                // them only where the image has pixels.
                pixels[y * w + x] = texel;
            }
        }
        words.push(Some(Texture::from_argb(w, h, pixels)));
    }
    (words, ch)
}
