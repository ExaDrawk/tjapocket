use super::*;

/// results_dan's `text()` options table.  `shadow_px < 0` and
/// `shadow_opacity < 0` take the module's layout defaults; `shadow_px == 0`
/// draws no shadow.
#[derive(Clone, Copy)]
pub(crate) struct DanTextStyle {
    pub(crate) color: u32,
    pub(crate) opacity: f32,
    pub(crate) scale: f32,
    pub(crate) max_w: f32,
    pub(crate) shadow_px: f32,
    pub(crate) shadow_color: u32,
    pub(crate) shadow_opacity: f32,
    pub(crate) outline: Option<(u32, f32)>,
}

impl DanTextStyle {
    pub(crate) fn new(color: u32) -> Self {
        Self {
            color,
            opacity: 1.0,
            scale: 1.0,
            max_w: 0.0,
            shadow_px: -1.0,
            shadow_color: 0,
            shadow_opacity: -1.0,
            outline: None,
        }
    }

    pub(crate) fn no_shadow(mut self) -> Self {
        self.shadow_px = 0.0;
        self
    }
    pub(crate) fn shadow(mut self, px: f32, color: u32, opacity: f32) -> Self {
        self.shadow_px = px;
        self.shadow_color = color;
        self.shadow_opacity = opacity;
        self
    }

    pub(crate) fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub(crate) fn max_width(mut self, max_w: f32) -> Self {
        self.max_w = max_w;
        self
    }

    pub(crate) fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

/// `results_dan/Script.lua` text(): the composed box keeps OpenTaiko's 25 px
/// padding on each side and under the ink, its ink is squished into `maxW`
/// (the padding keeps its size), the box is anchored at (x, y) and the whole
/// line sits `nudge` units below the anchor.  A soft shadow is the same box
/// `shadow_px` lower.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dan_text(
    frame: &mut Frame,
    font: &mut GlyphFont,
    text: &str,
    (x, y): (f32, f32),
    anchor: f32,
    size_points: f32,
    gs: f32,
    style: DanTextStyle,
    layout: &Value,
) {
    if text.is_empty() || style.opacity <= 0.0 || size_points <= 0.0 {
        return;
    }
    let nudge = (25.0f32 / 2.0).floor() + json_f64(layout, "text_nudge", -1.0) as f32;
    let shadow_px = if style.shadow_px < 0.0 {
        json_f64(layout, "shadow_px", 2.0) as f32
    } else {
        style.shadow_px
    };
    let shadow = (shadow_px > 0.0).then(|| {
        let color = if style.shadow_color == 0 {
            color(&layout["shadow_color"], 0xFF14_1A30)
        } else {
            style.shadow_color
        };
        let opacity = if style.shadow_opacity < 0.0 {
            json_f64(layout, "shadow_opacity", 0.55) as f32
        } else {
            style.shadow_opacity
        };
        (shadow_px, color, opacity)
    });
    let (outline, outline_scale) = match style.outline {
        Some((outline, radius)) => {
            let base = open_taiko_outline_radius(open_taiko_text_size(size_points) * style.scale);
            (outline, radius / base.max(1e-3))
        }
        None => (0, 1.0),
    };
    crate::fonts::draw_lua_text(
        font,
        frame,
        &crate::fonts::LuaText {
            text,
            position: (x, y),
            anchor: (anchor, 0.5),
            points: size_points,
            scale: style.scale,
            max_width: if style.max_w > 0.0 {
                (style.max_w + 50.0) * style.scale
            } else {
                0.0
            },
            fill: style.color,
            outline,
            outline_scale,
            box_anchor: false,
            opacity: style.opacity,
            shadow,
            nudge,
            path: crate::fonts::TextPath::GlyphCached,
        },
        gs,
    );
}

/// Shared layout for one nameplate line: centred on `(x, y)` in 1920x1080
/// points and squeezed into `max_width`.
pub(crate) struct PlateText<'a, 'p> {
    pub font: &'a mut GlyphFont,
    pub frame: &'a mut Frame<'p>,
    pub text: &'a str,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub max_width: f32,
    pub opacity: f32,
    pub gs: f32,
}

/// A nameplate font line, centred on (x, y) in 1920x1080 points and squeezed
/// into max_width.  Nameplate text has no `text()` nudge and always outlines.
pub(crate) fn draw_plate_text<'a, 'p>(draw: PlateText<'a, 'p>, color: u32) {
    draw_plate_text_outlined(draw, color, true);
}

pub(crate) fn draw_plate_text_outlined<'a, 'p>(
    draw: PlateText<'a, 'p>,
    color: u32,
    outlined: bool,
) {
    let PlateText {
        font,
        frame,
        text,
        x,
        y,
        size,
        max_width,
        opacity,
        gs,
    } = draw;
    crate::fonts::draw_lua_text(
        font,
        frame,
        &crate::fonts::LuaText {
            text,
            position: (x, y),
            anchor: (0.5, 0.5),
            points: size,
            scale: 1.0,
            max_width,
            fill: color,
            outline: if outlined { 0xFF00_0000 } else { 0 },
            outline_scale: 1.0,
            box_anchor: true,
            opacity,
            shadow: None,
            nudge: 0.0,
            path: crate::fonts::TextPath::GlyphCached,
        },
        gs,
    );
}

/// A nameplate dan line with the module's vertical gradient fill
/// (`<g.#FFE34A.#EA9622>`, `LuaGlyphText`'s gradient token) and the black edge.
pub(crate) fn draw_plate_text_gradient<'a, 'p>(
    draw: PlateText<'a, 'p>,
    top_color: u32,
    bottom_color: u32,
) {
    let PlateText {
        font,
        frame,
        text,
        x,
        y,
        size,
        max_width,
        opacity,
        gs,
    } = draw;
    if text.is_empty() || opacity <= 0.0 {
        return;
    }
    let size_px = open_taiko_text_size(size) * gs;
    let pad = 25.0 * gs;
    let ink = font.measure_text(text, size_px);
    // The dan slot's max width (100 px) never squishes a dan title; the
    // gradient token goes through the same 25 px box as the solid fill.
    let box_w = ink + 2.0 * pad;
    let box_height = (font.body_height(open_taiko_text_size(size)).ceil() + 25.0) * gs;
    let left = x * gs - box_w / 2.0 + pad;
    let top = y * gs - box_height / 2.0;
    font.draw_styled_text(
        frame,
        text,
        left,
        top,
        size_px,
        tja_render::font::TextFill::Gradient(
            with_alpha(top_color, opacity),
            with_alpha(bottom_color, opacity),
        ),
        Some((
            with_alpha(0xFF00_0000, opacity),
            open_taiko_outline_radius(size_px),
        )),
    );
    let _ = max_width;
}

pub(crate) fn ease_out(value: f64) -> f64 {
    let x = draw_progress(value);
    1.0 - (1.0 - x).powi(3)
}

/// `drawBackground`'s `since = clock - grade.glow`: `None` until the light
/// starts (`grade.glow` is `t0 + glow_at`, or a `jumpNow()` skip's clock).
pub(crate) fn grade_light_since(clock: f64, glow_start: f64) -> Option<f64> {
    (clock >= glow_start).then_some(clock - glow_start)
}

/// `b:SetRotation(clock * A3.back_deg_per_ms)`: the turning background uses
/// the absolute clock; the renderer turns the other way from `SetRotation`.
pub(crate) fn grade_back_rotation(clock: f64, deg_per_ms: f64) -> f32 {
    -(clock * deg_per_ms) as f32
}

/// `buildIntro` (Script.lua:313-318): `tiles[k] = tiles_at + (k - 1) * step`,
/// then `stamp = tiles[#tiles] + tile_ms + stamp_delay`.
pub(crate) fn stamp_at_ms(animation: &Value, exams: usize) -> f64 {
    let n = exams.max(1);
    json_f64(animation, "tiles_at", 950.0)
        + (n - 1) as f64 * json_f64(animation, "tile_step", 110.0)
        + json_f64(animation, "tile_ms", 280.0)
        + json_f64(animation, "stamp_delay", 250.0)
}

pub(crate) fn ease_in_out(value: f64) -> f64 {
    let x = draw_progress(value);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
    }
}

pub(crate) fn ease_out_back(value: f64, strength: f64) -> f64 {
    let x = draw_progress(value) - 1.0;
    1.0 + (strength + 1.0) * x.powi(3) + strength * x.powi(2)
}

pub(crate) fn pop_scale(value: f64, overshoot: f64) -> f64 {
    if value <= 0.0 {
        0.0
    } else if value < 0.6 {
        overshoot * ease_out(value / 0.6)
    } else {
        overshoot + (1.0 - overshoot) * ease_out((value - 0.6) / 0.4)
    }
}

pub(crate) fn exam_status_index(status: DanExamStatus) -> usize {
    match status {
        DanExamStatus::Failure => 0,
        DanExamStatus::Success => 1,
        DanExamStatus::BetterSuccess => 2,
    }
}

pub(crate) fn modern_exam_name(kind: DanExamType) -> String {
    texture::localized_text(match kind {
        DanExamType::Gauge => "魂ゲージ",
        DanExamType::Score => "スコア",
        DanExamType::Accuracy => "精度",
        DanExamType::PercentPerfect => "良率",
        DanExamType::Roll => "連打数",
        DanExamType::Hit => "打数",
        DanExamType::Combo => "コンボ",
        DanExamType::JudgePerfect => "良の数",
        DanExamType::JudgeGood => "可の数",
        DanExamType::JudgeBad => "不可の数",
        DanExamType::JudgeAlib => "アドリブ",
        DanExamType::JudgeMine => "地雷",
    })
}

pub(crate) fn ordinal(n: usize) -> String {
    let suffix = if (11..=13).contains(&(n % 100)) {
        "th"
    } else {
        match n % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

pub(crate) fn exam_value_text(exam: &DanExamResult) -> String {
    // `value` is the played amount for every exam type (OpenTaiko's count(e)):
    // a "less than" exam reports the bad notes actually hit, not the remaining
    // allowance, so the tile reads 0 for a clean run.
    exam_amount_text(exam.exam.kind, exam.value.max(0.0))
}

/// results_dan's `shown(e, count(e))`: a "less than" exam shows what was left.
pub(crate) fn exam_shown_text(kind: DanExamType, less: bool, red_value: i32, value: f64) -> String {
    let amount = if less {
        (red_value as f64 - value).max(0.0)
    } else {
        value
    };
    exam_amount_text(kind, amount)
}

/// results_dan's SEPARATOR between a per-song exam's values.
pub(crate) const SEPARATOR: &str = "·";

/// The dan select's song stamp colour (the last one for every later song).
pub(crate) fn stamp_color(layout: &Value, index: usize) -> u32 {
    let list = layout["stamp_colors"]["list"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let value = list
        .get(index.min(list.len().saturating_sub(1)))
        .cloned()
        .unwrap_or(Value::from(0xFF0000));
    color(&value, 0xFFFF_0000)
}

/// The stamp colour times `shade`, for the ordinal's text shadow.
pub(crate) fn stamp_shade(layout: &Value, index: usize) -> u32 {
    shade_color(
        stamp_color(layout, index),
        json_f64(&layout["stamp_colors"], "shade", 0.45) as f32,
    )
}

/// `Config.color`: a packed ARGB colour's channels multiplied by `shade`,
/// truncated to 8 bits (the PC's `(int)` cast, not rounded).  Shared by the
/// result stamps and the dan select's ordinal outline.
pub(crate) fn shade_color(color: u32, shade: f32) -> u32 {
    let shade = shade.clamp(0.0, 1.0);
    let channel = |shift: u32| (((color >> shift) & 0xFF) as f32 * shade).floor() as u32;
    0xFF00_0000 | (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

/// The stage background's gradient map: the source luma picks a colour stop
/// (CTexture's gradient shader with blend 1 replaces the RGB, keeps the alpha).
pub(crate) fn draw_luma_stops(
    frame: &mut Frame,
    texture: &Texture,
    left: f32,
    top: f32,
    w: f32,
    h: f32,
    stops: &[(f64, f64, f64, f64)],
) {
    if frame.is_gpu() && !frame.rasterizes() {
        let (width, height) = (frame.width, frame.height);
        let (origin_x, origin_y) = (frame.origin_x, frame.origin_y);
        let mut scratch = vec![0u32; width * height];
        {
            let mut cpu = Frame::new_viewport(&mut scratch, width, height, origin_x, origin_y);
            draw_luma_stops(&mut cpu, texture, left, top, w, h, stops);
        }
        record_pixel_layer(frame, &scratch, width, height);
        return;
    }
    if texture.width == 0 || texture.height == 0 || w <= 0.0 || h <= 0.0 || stops.is_empty() {
        return;
    }
    let origin_x = frame.origin_x;
    let origin_y = frame.origin_y;
    let x0 = (left - origin_x).max(0.0) as usize;
    let y0 = (top - origin_y).max(0.0) as usize;
    let x1 = ((left - origin_x) + w).min(frame.width as f32) as usize;
    let y1 = ((top - origin_y) + h).min(frame.height as f32) as usize;
    let sample = |luma: f64| -> (u32, u32, u32) {
        let mut previous = stops[0];
        for stop in stops {
            if luma <= stop.0 {
                let span = (stop.0 - previous.0).max(1e-6);
                let k = ((luma - previous.0) / span).clamp(0.0, 1.0);
                let mix = |a: f64, b: f64| (a + (b - a) * k + 0.5) as u32;
                return (
                    mix(previous.1, stop.1),
                    mix(previous.2, stop.2),
                    mix(previous.3, stop.3),
                );
            }
            previous = *stop;
        }
        (
            previous.1.round() as u32,
            previous.2.round() as u32,
            previous.3.round() as u32,
        )
    };
    for y in y0..y1 {
        let sy = (((y as f32 + 0.5 - (top - origin_y)) / h) * texture.height as f32) as usize;
        let sy = sy.min(texture.height - 1);
        for x in x0..x1 {
            let sx = (((x as f32 + 0.5 - (left - origin_x)) / w) * texture.width as f32) as usize;
            let sx = sx.min(texture.width - 1);
            let texel = texture.pixels[sy * texture.width + sx];
            let alpha = (texel >> 24) as f32 / 255.0;
            if alpha <= 0.0 {
                continue;
            }
            let luma = (0.299 * ((texel >> 16) & 0xFF) as f64
                + 0.587 * ((texel >> 8) & 0xFF) as f64
                + 0.114 * (texel & 0xFF) as f64)
                / 255.0;
            let (r, g, b) = sample(luma);
            let pixel = &mut frame.pixels[y * frame.width + x];
            *pixel = tja_render::blend_colors(*pixel, r, g, b, alpha);
        }
    }
}

/// The dan chart's plate frame and tint (`info.DanTick` / `info.DanTickColor`,
/// which the dan has once: its first song's).
pub(crate) fn dan_plate_tick(result: &PlayResultTja) -> (i32, tja_core::DanTickColor) {
    result
        .dan_song_results
        .first()
        .map_or((0, tja_core::DanTickColor::WHITE), |song| {
            (song.tick, song.tick_color)
        })
}

/// `buildExams`: the soul-gauge exam (or the first exam when the grid could
/// not hold the rest) takes the bar row, the others fill the grid.
pub(crate) fn exam_items(exams: &[DanExamResult]) -> (Option<GroupedExam>, Vec<GroupedExam>) {
    let grouped = grouped_exams(exams, None);
    let mut grid = Vec::new();
    let mut bar = None;
    for item in grouped {
        if bar.is_none() && item.exam.exam.kind == DanExamType::Gauge {
            bar = Some(item);
        } else {
            grid.push(item);
        }
    }
    if bar.is_none() && grid.len() > 6 {
        bar = Some(grid.remove(0));
    }
    (bar, grid)
}

/// `barItem` for the details screen.
pub(crate) fn bar_item(exams: &[DanExamResult]) -> Option<GroupedExam> {
    exam_items(exams).0
}

/// The best amount saved before this play for an exam and song
/// (`info.PreviousBestAmount`), supplied by the caller through
/// [`DanResultUi::exam_bests`].
pub(crate) fn exam_best(ui: &DanResultUi, exam: &DanExamResult, song: usize) -> Option<f64> {
    let slot = exam.exam.slot.max(1) as usize - 1;
    ui.exam_bests
        .get(slot)
        .and_then(|songs| songs.get(song).copied().flatten())
}

/// `barFonts.level:GetText(...)`: a whole string texture (ink + 25 px each
/// side) centred on (cx, cy), squished into `max_w` pixels when wider.
/// Returns the drawn box width, which the "+" of a plus level hangs off.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_level_text(
    font: &mut GlyphFont,
    frame: &mut Frame,
    text: &str,
    cx: f32,
    cy: f32,
    size_px: f32,
    max_w: f32,
    outline: u32,
    gs: f32,
) -> f32 {
    let pad = 25.0 * gs;
    let ink = font.measure_text(text, size_px);
    let natural = ink + 2.0 * pad;
    let squish = if max_w > 0.0 && natural > max_w * gs {
        max_w * gs / natural
    } else {
        1.0
    };
    let box_w = natural * squish;
    let base = size_px / gs;
    let box_h = (font.body_height(base).ceil() + 25.0) * gs;
    // results_dan.lua binds the bar level to TEXT:Create, i.e. the whole-
    // string texture path rather than the glyph cache.  `GetText` draws a
    // bitmap with 25 px clear on each side, so its `DrawAtAnchor("center")`
    // puts the *ink* centre on (cx, cy); the pen must start at ink / 2.
    font.draw_string_texture_text_scaled(
        frame,
        text,
        cx - ink / 2.0,
        cy - box_h / 2.0,
        size_px,
        squish,
        0xFFFF_FFFF,
        outline,
        open_taiko_outline_radius(size_px),
    );
    box_w
}

pub(crate) fn exam_amount_text(kind: DanExamType, value: f64) -> String {
    if matches!(
        kind,
        DanExamType::Gauge | DanExamType::Accuracy | DanExamType::PercentPerfect
    ) {
        format!("{:.0}%", value)
    } else {
        format!("{:.0}", value)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn text_left(
    frame: &mut Frame,
    font: &mut GlyphFont,
    gs: f32,
    text: &str,
    x: f32,
    y: f32,
    size: f32,
    style: DanTextStyle,
    layout: &Value,
) {
    dan_text(frame, font, text, (x, y), 0.0, size, gs, style, layout);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn text_center(
    frame: &mut Frame,
    font: &mut GlyphFont,
    gs: f32,
    text: &str,
    center_x: f32,
    center_y: f32,
    size: f32,
    style: DanTextStyle,
    layout: &Value,
) {
    dan_text(
        frame,
        font,
        text,
        (center_x, center_y),
        0.5,
        size,
        gs,
        style,
        layout,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn text_right(
    frame: &mut Frame,
    font: &mut GlyphFont,
    gs: f32,
    text: &str,
    right_x: f32,
    center_y: f32,
    size: f32,
    style: DanTextStyle,
    layout: &Value,
) {
    dan_text(
        frame,
        font,
        text,
        (right_x, center_y),
        1.0,
        size,
        gs,
        style,
        layout,
    );
}
