//! OpenTaiko and TJA Pocket font resolution for skin text.

use std::path::{Path, PathBuf};

use tja_render::font::{GlyphFont, TextFill, MS_UI_GOTHIC_LINE_METRICS};

use crate::config::SkinConfig;

/// The baked string texture's padding: 25 px left and right, 25 px at the
/// bottom, none at the top (see [`draw_lua_text`]).
pub const TEXT_TEXTURE_PAD: f32 = 25.0;

/// CSkiaSharpTextRenderer.Initialize uses point size * 1.3, and the
/// song-select actors draw a round stroke with edge_Ratio = 30.
pub fn open_taiko_text_size(points: f32) -> f32 {
    points * 1.3
}

pub fn open_taiko_outline_radius(pixel_size: f32) -> f32 {
    pixel_size * 4.0 / 30.0
}

/// CPrivateFont.DrawPrivateFont's `LineAlignment.Near` layout, for the default
/// font standing in for MS UI Gothic: the glyph bitmap's top so that the
/// baseline lands where the PC puts it inside a texture centred on `center_y`.
///
/// C# bakes the string into a bitmap of `MeasureText.Height + 5 + 2 * edge`
/// and centres that whole bitmap (`CPrivateFont.cs:405-412`,
/// `CTexture.cs:363-365`); the text itself starts at the bitmap top
/// (`CPrivateFont.cs:418`). Returns `None` when the font has its own metrics,
/// so skins with their own font keep the plain line-box centring.
pub fn pc_near_text_top(font: &GlyphFont, center_y: f32, size: f32) -> Option<f32> {
    let (ascent, descent, _) = font.pc_line_metrics()?;
    let points = size / 1.3;
    let em = points * 96.0 / 72.0;
    let edge = (10.0 * points / 30.0).floor();
    let bitmap_height = ((ascent + descent) * em).ceil() + 5.0 + 2.0 * edge;
    let baseline = center_y - bitmap_height / 2.0 + ascent * em;
    Some(baseline - font.ascent(size).round())
}

/// Which PC text renderer a line comes from.  OpenTaiko's Lua binds two text
/// classes, and they composite the same glyph mask differently on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextPath {
    /// `TEXT:CreateGlyphCached` (`LuaGlyphText`): one atlas quad per glyph.
    #[default]
    GlyphCached,
    /// `TEXT:Create` + `GetText` (`LuaText`): a whole-string bitmap uploaded as
    /// a `CTexture`, composited through the string texture alpha transfer.
    StringTexture,
}

/// One glyph-composed line exactly as `LuaGlyphText.Draw` composes it: the
/// 25 px left/right/bottom padding of the baked string texture, the ink squished
/// into `max_width` (the padding keeps its size), the anchor, the per-line
/// `nudge`, an optional soft shadow, and the round edge stroke under the fill.
///
/// `position` is in 1920x1080 skin units.  With `box_anchor` the position
/// anchors the padded box (`Font:Draw`'s own anchor, what the nameplate uses);
/// without it the position is the ink target of the module `text()` helpers
/// (left = ink's left edge, centre = ink's centre, right = ink's right edge).
#[derive(Clone, Copy, Debug)]
pub struct LuaText<'a> {
    pub text: &'a str,
    pub position: (f32, f32),
    pub anchor: (f32, f32),
    /// Point size, converted with `TextSize = points * 1.3`.
    pub points: f32,
    /// The module's `scale` argument (geometry and glyph size).
    pub scale: f32,
    /// The padded box's max width in skin units (0 = none), like
    /// `Font:Draw`'s `maxsize` / `text()`'s `maxW + 2 * pad`.
    pub max_width: f32,
    pub fill: u32,
    /// 0 alpha = no edge stroke.
    pub outline: u32,
    /// 1.0 = the PC's own edge width (`TextSize * 8/30`).
    pub outline_scale: f32,
    pub box_anchor: bool,
    pub opacity: f32,
    /// `(px below, colour, opacity multiplier)`.
    pub shadow: Option<(f32, u32, f32)>,
    /// Extra vertical offset in skin units (`text()`'s `nudge`).
    pub nudge: f32,
    /// Which OpenTaiko text class drew the line (see [`TextPath`]).
    pub path: TextPath,
}

impl<'a> LuaText<'a> {
    pub fn new(text: &'a str, position: (f32, f32), points: f32, fill: u32) -> Self {
        Self {
            text,
            position,
            anchor: (0.5, 0.5),
            points,
            scale: 1.0,
            max_width: 0.0,
            fill,
            outline: 0,
            outline_scale: 1.0,
            box_anchor: true,
            opacity: 1.0,
            shadow: None,
            nudge: 0.0,
            path: TextPath::GlyphCached,
        }
    }
}

/// One colour override of a `<c.#fore.#outline[width]>` or `<g.#top.#bottom>` tag
/// (GlyphTextLayout.cs:14-58). `None` fields keep the enclosing style.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TagStyle {
    /// `#rrggbb` (opaque when drawn).
    pub fore: Option<u32>,
    pub outline: Option<u32>,
    pub grad_top: Option<u32>,
    pub grad_bottom: Option<u32>,
    pub outline_width: Option<f32>,
}

/// A run of visible text with the style the tags around it leave active.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TagRun<'a> {
    pub text: &'a str,
    pub style: TagStyle,
}

/// One tag: `true` closes the current style, otherwise the style it pushes.
fn parse_tag(tag: &str) -> Option<(bool, TagStyle)> {
    let inner = tag.strip_prefix('<')?.strip_suffix('>')?;
    let (close, body) = match inner.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, inner),
    };
    let (body, width) = match body.rfind('[') {
        Some(at) => {
            let width = body.get(at + 1..body.len().checked_sub(1)?)?;
            (body.get(..at)?, Some(width.parse::<f32>().ok()?))
        }
        None => (body, None),
    };
    let mut parts = body.split('.');
    let kind = parts.next()?;
    if kind != "g" && kind != "c" {
        return None;
    }
    let mut colors = Vec::new();
    for part in parts {
        let hex = part.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        colors.push(u32::from_str_radix(hex, 16).ok()?);
    }
    if close {
        // C# pops the current style for any closing tag (GlyphTextLayout.cs:39-42).
        return Some((true, TagStyle::default()));
    }
    let mut style = TagStyle::default();
    if kind == "g" {
        if colors.len() >= 2 {
            style.grad_top = Some(colors[0]);
            style.grad_bottom = Some(colors[1]);
        }
    } else {
        style.fore = colors.first().copied();
        style.outline = colors.get(1).copied();
        style.outline_width = width;
    }
    Some((false, style))
}

fn inherit(current: TagStyle, tag: TagStyle) -> TagStyle {
    TagStyle {
        fore: tag.fore.or(current.fore),
        outline: tag.outline.or(current.outline),
        grad_top: tag.grad_top.or(current.grad_top),
        grad_bottom: tag.grad_bottom.or(current.grad_bottom),
        outline_width: tag.outline_width.or(current.outline_width),
    }
}

/// Split `text` into visible runs and the style active over each, following
/// `GlyphTextLayout.Tokenize` (GlyphTextLayout.cs:28-59): tags nest, an unclosed
/// tag runs to the end, and the tag text itself is never drawn.
pub fn tag_runs(text: &str) -> Vec<TagRun<'_>> {
    let mut runs = Vec::new();
    let mut stack: Vec<TagStyle> = Vec::new();
    let mut current = TagStyle::default();
    let mut last = 0;
    let mut at = 0;
    while let Some(relative) = text[at..].find('<') {
        let start = at + relative;
        let Some(relative_end) = text[start..].find('>') else {
            break;
        };
        let end = start + relative_end + 1;
        if let Some((close, tag)) = parse_tag(&text[start..end]) {
            if start > last {
                runs.push(TagRun {
                    text: &text[last..start],
                    style: current,
                });
            }
            if close {
                current = stack.pop().unwrap_or_default();
            } else {
                stack.push(current);
                current = inherit(current, tag);
            }
            last = end;
            at = end;
        } else {
            at = start + 1;
        }
    }
    if last < text.len() {
        runs.push(TagRun {
            text: &text[last..],
            style: current,
        });
    }
    runs
}

/// `text` with its colour tags removed (what is measured and drawn as glyphs).
pub fn tag_visible_text(text: &str) -> String {
    tag_runs(text).iter().map(|run| run.text).collect()
}

/// Draw one [`LuaText`] line.  Returns the composed box width in skin units.
pub fn draw_lua_text(
    font: &mut GlyphFont,
    frame: &mut tja_render::Frame,
    style: &LuaText,
    gs: f32,
) -> f32 {
    if style.text.is_empty() || style.opacity <= 0.0 || style.points <= 0.0 {
        return 0.0;
    }
    let runs = tag_runs(style.text);
    let visible: String = runs.iter().map(|run| run.text).collect();
    if visible.is_empty() {
        return 0.0;
    }
    let unit = style.scale * gs;
    let size = open_taiko_text_size(style.points) * unit;
    let pad = TEXT_TEXTURE_PAD * unit;
    // The tags are not glyphs: measure and draw only the visible runs (kerning
    // is kept inside a run and dropped across a style change, as C# does).
    let ink: f32 = runs
        .iter()
        .map(|run| font.measure_text(run.text, size))
        .sum();
    let natural = ink + 2.0 * pad;
    let max_w = if style.max_width > 0.0 {
        style.max_width * gs
    } else {
        0.0
    };
    let (squish, box_w) = if max_w > 0.0 && natural > max_w {
        let ink_room = max_w - 2.0 * pad;
        if ink_room > 0.0 && ink > 0.0 {
            ((ink_room / ink).min(1.0), max_w)
        } else {
            let f = (max_w / natural).min(1.0);
            (f, natural * f)
        }
    } else {
        (1.0, natural)
    };
    let body = font.body_height(open_taiko_text_size(style.points)).ceil();
    let box_h = (body + TEXT_TEXTURE_PAD) * unit;
    let (ax, ay) = style.anchor;
    // The pen origin of the first glyph: the box's left edge plus the left
    // padding, shifted by `text()`'s own padding anchor when the caller anchors
    // the ink rather than the box.
    let pad_anchor = if style.box_anchor {
        0.0
    } else if ax <= 0.0 {
        -pad
    } else if ax >= 1.0 {
        pad
    } else {
        0.0
    };
    let pen_x = style.position.0 * gs - ax * box_w + pad_anchor + pad;
    let top = style.position.1 * gs + style.nudge * unit - ay * box_h;
    let radius = if (style.outline >> 24) != 0 {
        open_taiko_outline_radius(size) * style.outline_scale
    } else {
        0.0
    };
    if let Some((shadow_px, shadow_color, shadow_opacity)) = style.shadow {
        font.draw_outlined_text_scaled(
            frame,
            &visible,
            pen_x,
            top + shadow_px * gs,
            size,
            squish,
            with_opacity(shadow_color, style.opacity * shadow_opacity),
            0,
            0.0,
        );
    }
    let (fill, outline_color) = (
        with_opacity(style.fill, style.opacity),
        if radius > 0.0 {
            with_opacity(style.outline, style.opacity)
        } else {
            0
        },
    );
    let mut pen = pen_x;
    for run in &runs {
        if run.text.is_empty() {
            continue;
        }
        let run_fill = run.style.fore.map_or(fill, |color| {
            with_opacity(0xFF00_0000 | color, style.opacity)
        });
        let run_outline = run.style.outline.map_or(outline_color, |color| {
            with_opacity(0xFF00_0000 | color, style.opacity)
        });
        match (run.style.grad_top, run.style.grad_bottom) {
            (Some(top_color), Some(bottom_color)) => font.draw_styled_text_scaled(
                frame,
                run.text,
                pen,
                top,
                size,
                squish,
                TextFill::Gradient(
                    with_opacity(0xFF00_0000 | top_color, style.opacity),
                    with_opacity(0xFF00_0000 | bottom_color, style.opacity),
                ),
                run_outline,
                radius,
            ),
            _ => match style.path {
                TextPath::GlyphCached => font.draw_outlined_text_scaled(
                    frame,
                    run.text,
                    pen,
                    top,
                    size,
                    squish,
                    run_fill,
                    run_outline,
                    radius,
                ),
                TextPath::StringTexture => font.draw_string_texture_text_scaled(
                    frame,
                    run.text,
                    pen,
                    top,
                    size,
                    squish,
                    run_fill,
                    run_outline,
                    radius,
                ),
            },
        }
        pen += font.measure_text(run.text, size) * squish;
    }
    box_w / gs
}

fn with_opacity(color: u32, opacity: f32) -> u32 {
    let alpha = ((color >> 24) & 0xFF) as f32 * opacity.clamp(0.0, 1.0);
    (color & 0x00FF_FFFF) | ((alpha.round().min(255.0) as u32) << 24)
}

/// CSkiaSharpTextRenderer stacks each line at -25px: the final texture has
/// 25px left/right padding, no top padding and 25px bottom padding.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_panel_text(
    font: &mut GlyphFont,
    frame: &mut tja_render::Frame,
    text: &str,
    position: (f32, f32),
    anchor: (f32, f32),
    points: f32,
    max_width: f32,
    colors: (u32, u32),
    outline_scale: f32,
    gs: f32,
) {
    draw_panel_text_as(
        font,
        frame,
        text,
        position,
        anchor,
        points,
        max_width,
        colors,
        outline_scale,
        gs,
        TextPath::GlyphCached,
    );
}

/// A line the PC draws through `TEXT:Create`/`GetText` (`LuaText`), i.e. as a
/// whole-string texture rather than as glyph-cached quads.
#[allow(clippy::too_many_arguments)]
pub fn draw_panel_text_string(
    font: &mut GlyphFont,
    frame: &mut tja_render::Frame,
    text: &str,
    position: (f32, f32),
    anchor: (f32, f32),
    points: f32,
    max_width: f32,
    colors: (u32, u32),
    outline_scale: f32,
    gs: f32,
) {
    draw_panel_text_as(
        font,
        frame,
        text,
        position,
        anchor,
        points,
        max_width,
        colors,
        outline_scale,
        gs,
        TextPath::StringTexture,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_panel_text_as(
    font: &mut GlyphFont,
    frame: &mut tja_render::Frame,
    text: &str,
    position: (f32, f32),
    anchor: (f32, f32),
    points: f32,
    max_width: f32,
    colors: (u32, u32),
    outline_scale: f32,
    gs: f32,
    path: TextPath,
) {
    let style = LuaText {
        anchor,
        max_width,
        outline: colors.1,
        outline_scale,
        path,
        ..LuaText::new(text, position, points, colors.0)
    };
    draw_lua_text(font, frame, &style, gs);
}

/// Skia's `WrapToLines`: greedy at the layout's width, breaking at spaces when the line has one.
/// Shared by the hand-written song-select text and `TEXT:CreateGlyphCached`'s `WrapToLines`.
pub fn wrap_lines(font: &GlyphFont, text: &str, width: f32, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut line_width = 0.0;
    let mut last_space: Option<usize> = None;
    for ch in text.chars() {
        let advance = font.measure_text(&ch.to_string(), size);
        if line_width + advance > width && !line.is_empty() {
            if let Some(space) = last_space {
                let tail = line.split_off(space + 1);
                let head = line.trim_end().to_owned();
                lines.push(head);
                line = tail;
            } else {
                lines.push(std::mem::take(&mut line));
            }
            line_width = font.measure_text(&line, size);
            last_space = line.rfind(' ');
        }
        if ch == ' ' {
            last_space = Some(line.chars().count());
        }
        line.push(ch);
        line_width += advance;
    }
    if !line.is_empty() {
        lines.push(line.trim_end().to_owned());
    }
    lines
}

#[derive(Default)]
pub struct SkinFonts {
    pub main: Option<GlyphFont>,
    pub boxed: Option<GlyphFont>,
}

impl SkinFonts {
    pub fn configured_main(dir: &Path, config: &SkinConfig) -> Option<GlyphFont> {
        let overlay = read_overlay(dir);
        let language = language_code(
            overlay
                .get("font_locale")
                .map(String::as_str)
                .unwrap_or("ja"),
        );
        load_configured_font(
            dir,
            config,
            overlay.get("font_main").map(String::as_str),
            &format!("FontName{language}"),
            "FontName",
        )
    }

    pub fn load(dir: &Path, config: &SkinConfig) -> SkinFonts {
        let overlay = read_overlay(dir);
        let locale = overlay
            .get("font_locale")
            .map(String::as_str)
            .unwrap_or("ja");
        let language = language_code(locale);
        let main = load_font(
            dir,
            config,
            overlay.get("font_main").map(String::as_str),
            &format!("FontName{language}"),
            "FontName",
            &[
                "Fonts/NotoSansJP-Medium.ttf",
                "fonts/NotoSansJP-Medium.ttf",
                "fonts/ja/NotoSansJP-Medium.ttf",
                "Fonts/MPLUSRounded1c-Medium.ttf",
                "Fonts/MPLUSRounded1c-Regular.ttf",
                "fonts/MPLUSRounded1c-Medium.ttf",
                "fonts/MPLUSRounded1c-Regular.ttf",
            ],
        );
        let boxed = load_font(
            dir,
            config,
            overlay.get("font_box").map(String::as_str),
            &format!("BoxFontName{language}"),
            "BoxFontName",
            &[
                "Fonts/NotoSansJP-Regular.ttf",
                "fonts/NotoSansJP-Regular.ttf",
                "fonts/ja/NotoSansJP-Regular.ttf",
                "Fonts/MPLUSRounded1c-Regular.ttf",
                "Fonts/MPLUSRounded1c-Medium.ttf",
                "fonts/MPLUSRounded1c-Regular.ttf",
                "fonts/MPLUSRounded1c-Medium.ttf",
            ],
        );
        SkinFonts { main, boxed }
    }
}

fn load_font(
    dir: &Path,
    config: &SkinConfig,
    overlay_path: Option<&str>,
    localized_key: &str,
    generic_key: &str,
    fallbacks: &[&str],
) -> Option<GlyphFont> {
    if let Some(font) = load_selected_font(dir) {
        return Some(font);
    }
    if let Some(font) = load_configured_font(dir, config, overlay_path, localized_key, generic_key)
    {
        return Some(font);
    }
    for relative in fallbacks {
        if let Some(font) = load_skin_file(dir, relative) {
            return Some(font);
        }
    }
    for path in skin_font_files(dir) {
        if let Ok(font) = GlyphFont::from_file(&path) {
            return Some(font);
        }
    }
    for relative in fallbacks {
        if let Some(font) = load_bundled_asset_sibling(dir, relative) {
            return Some(font);
        }
    }
    // The fallback stands in for 0.5.3's system `FontName` default (MS UI
    // Gothic, CConfigIni.cs:1365): place it with the PC's vertical metrics.
    load_default_font(dir).map(|font| font.with_pc_line_metrics(MS_UI_GOTHIC_LINE_METRICS))
}

fn load_configured_font(
    dir: &Path,
    config: &SkinConfig,
    overlay_path: Option<&str>,
    localized_key: &str,
    generic_key: &str,
) -> Option<GlyphFont> {
    let configured = config
        .get(localized_key)
        .into_iter()
        .chain(config.get(generic_key))
        .chain(overlay_path);
    for relative in configured {
        if let Some(font) =
            load_skin_file(dir, relative).or_else(|| load_named_skin_font(dir, relative))
        {
            return Some(font);
        }
    }
    None
}

fn skin_font_files(dir: &Path) -> Vec<PathBuf> {
    fn collect(root: &Path, path: &Path, depth: usize, files: &mut Vec<PathBuf>) {
        if depth == 0 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(path) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let Ok(path) = entry.path().canonicalize() else {
                continue;
            };
            if !path.starts_with(root) {
                continue;
            }
            if path.is_dir() {
                collect(root, &path, depth - 1, files);
            } else if path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                ["ttf", "otf", "ttc"]
                    .iter()
                    .any(|ext| s.eq_ignore_ascii_case(ext))
            }) {
                files.push(path);
            }
        }
    }
    let Ok(root) = dir.canonicalize() else {
        return Vec::new();
    };
    let mut files = Vec::new();
    collect(&root, &root.join("Fonts"), 3, &mut files);
    collect(&root, &root.join("fonts"), 3, &mut files);
    files.sort();
    files.dedup();
    files
}

fn load_named_skin_font(dir: &Path, name: &str) -> Option<GlyphFont> {
    if name.contains(['/', '\\']) || name.contains("..") {
        return None;
    }
    let files = skin_font_files(dir);
    for path in &files {
        if path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
            || path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        {
            if let Ok(font) = GlyphFont::from_file(path) {
                return Some(font);
            }
        }
    }
    files.iter().find_map(|path| {
        let font = GlyphFont::from_file(path).ok()?;
        font.name()
            .is_some_and(|s| s.eq_ignore_ascii_case(name))
            .then_some(font)
    })
}

fn load_selected_font(dir: &Path) -> Option<GlyphFont> {
    let root = dir
        .ancestors()
        .find(|root| root.join(".tjapocket-content.ini").is_file())?;
    let values = crate::read_kv_ini(&root.join(".tjapocket-content.ini"));
    let relative = values.get("Font").filter(|s| !s.is_empty())?;
    if let Some(path) = relative.strip_prefix("@system") {
        let path = Path::new(path).canonicalize().ok()?;
        if !["/system", "/product", "/system_ext", "/apex", "/data/fonts"]
            .iter()
            .any(|root| path.starts_with(root))
            || !path.is_file()
        {
            return None;
        }
        return GlyphFont::from_file(&path).ok();
    }
    load_skin_file(root, relative)
}

fn load_skin_file(dir: &Path, relative: &str) -> Option<GlyphFont> {
    let relative = relative.replace('\\', "/");
    let path = Path::new(&relative);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
    {
        return None;
    }
    let root = dir.canonicalize().ok()?;
    let candidate: PathBuf = root.join(path);
    let candidate = candidate.canonicalize().ok()?;
    if !candidate.starts_with(&root) || !candidate.is_file() {
        return None;
    }
    GlyphFont::from_file(&candidate).ok()
}

fn load_bundled_asset_sibling(dir: &Path, relative: &str) -> Option<GlyphFont> {
    let path = Path::new(relative);
    if path.is_absolute()
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
    {
        return None;
    }
    let root = dir.parent()?.canonicalize().ok()?;
    let candidate = root.join(path);
    let candidate = candidate.canonicalize().ok()?;
    if !candidate.starts_with(&root) || !candidate.is_file() {
        return None;
    }
    GlyphFont::from_file(&candidate).ok()
}

/// The shared Japanese default, the font OpenTaiko's own default skin uses:
/// `System/_defaults/Fonts/NotoSansJP-Medium.ttf` staged on device
/// (NativeSkin.kt), or a bundled skin's `Fonts` folder in the source assets
/// (`open-taiko/Fonts`). The file is the same Noto Sans JP face in every copy,
/// so the host and the device draw the same glyphs.
fn load_default_font(dir: &Path) -> Option<GlyphFont> {
    let file_name = "NotoSansJP-Medium.ttf";
    for ancestor in dir.ancestors() {
        for relative in [
            "_defaults/Fonts",
            "System/_defaults/Fonts",
            "open-taiko/Fonts",
        ] {
            if let Ok(font) = GlyphFont::from_file(&ancestor.join(relative).join(file_name)) {
                return Some(font);
            }
        }
    }
    None
}

fn language_code(locale: &str) -> String {
    match locale
        .trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("ja")
        .to_ascii_lowercase()
        .as_str()
    {
        "ja" | "jp" => "JA".to_string(),
        "zh" | "cn" => "ZH".to_string(),
        "ko" | "kr" => "KO".to_string(),
        language => language.to_ascii_uppercase(),
    }
}

fn read_overlay(dir: &Path) -> std::collections::HashMap<String, String> {
    let Ok(bytes) = std::fs::read(dir.join("TjaPocketConfig.ini")) else {
        return Default::default();
    };
    tja_core::decode(&bytes)
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            let key = key.trim().to_ascii_lowercase();
            matches!(key.as_str(), "font_locale" | "font_main" | "font_box")
                .then(|| (key, value.trim().to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        draw_panel_text, language_code, open_taiko_text_size, GlyphFont, SkinFonts,
        MS_UI_GOTHIC_LINE_METRICS,
    };
    use crate::SkinConfig;
    use std::path::Path;

    #[test]
    fn panel_anchors_use_the_final_cropped_texture_not_the_intermediate_bitmap() {
        if !bundle_font("MPLUSRounded1c-Medium.ttf").is_file() {
            eprintln!("skip: bundled font is not present");
            return;
        }
        // The padded box (ink + 25 px each side) is what the anchor places:
        // "left" puts the ink 25 px in from the point, "center" centres the
        // ink, "right" stops the ink 25 px short of it.
        let mut font = GlyphFont::from_file(&bundle_font("MPLUSRounded1c-Medium.ttf")).unwrap();
        let points = 20.0;
        let size = open_taiko_text_size(points);
        let text = "HHH";
        let ink = font.measure_text(text, size);
        for (anchor, expected) in [
            ((0.0, 0.0), (300.0 + 25.0, 300.0 + 25.0 + ink)),
            ((0.5, 0.5), (300.0 - ink / 2.0, 300.0 + ink / 2.0)),
            ((1.0, 0.5), (300.0 - 25.0 - ink, 300.0 - 25.0)),
        ] {
            let mut pixels = vec![0; 400 * 150];
            draw_panel_text(
                &mut font,
                &mut tja_render::Frame::new(&mut pixels, 400, 150),
                text,
                (300.0, 70.0),
                anchor,
                points,
                1000.0,
                (0xFFFF_FFFF, 0xFF00_0000),
                1.0,
                1.0,
            );
            let mut min_x = f32::MAX;
            let mut max_x = f32::MIN;
            for y in 0..150 {
                for x in 0..400 {
                    if pixels[y * 400 + x] >> 24 != 0 {
                        min_x = min_x.min(x as f32);
                        max_x = max_x.max(x as f32);
                    }
                }
            }
            assert!(max_x >= min_x, "the anchored line must draw");
            assert!(
                (min_x - expected.0).abs() <= 3.0,
                "{anchor:?}: ink left {min_x} vs {}",
                expected.0
            );
            assert!(
                (max_x - expected.1).abs() <= 3.0,
                "{anchor:?}: ink right {max_x} vs {}",
                expected.1
            );
        }
    }

    fn temp_skin(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tjaskin_fonts_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Fonts")).unwrap();
        dir
    }

    fn bundle_font(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts")
            .join(name)
    }

    fn bundled_japanese_font(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts")
            .join(name)
    }

    #[test]
    fn selects_skin_configured_locale_fonts_and_tjapocket_overrides() {
        if !bundle_font("MPLUSRounded1c-Medium.ttf").is_file()
            || !bundle_font("MPLUSRounded1c-Regular.ttf").is_file()
        {
            eprintln!("skip: bundled fonts are not present");
            return;
        }
        let dir = temp_skin("custom");
        let medium = bundle_font("MPLUSRounded1c-Medium.ttf");
        let regular = bundle_font("MPLUSRounded1c-Regular.ttf");
        std::fs::copy(&medium, dir.join("Fonts/main.ttf")).unwrap();
        std::fs::copy(&regular, dir.join("Fonts/box.ttf")).unwrap();
        std::fs::write(
            dir.join("SkinConfig.ini"),
            "Resolution=1920,1080\nFontNameJA=Fonts/main.ttf\nBoxFontNameJA=Fonts/box.ttf\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("TjaPocketConfig.ini"),
            "[TjaPocket]\nfont_locale=ja-JP\nfont_main=Fonts/box.ttf\nfont_box=Fonts/main.ttf\n",
        )
        .unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        let fonts = SkinFonts::load(&dir, &config);
        let configured_main = GlyphFont::from_file(&dir.join("Fonts/main.ttf")).unwrap();
        let configured_box = GlyphFont::from_file(&dir.join("Fonts/box.ttf")).unwrap();
        let default_main = GlyphFont::from_file(&bundled_japanese_font("NotoSansJP-Medium.ttf"))
            .expect("OpenTaiko Japanese language fallback font");

        assert!(
            (fonts.main.unwrap().measure_text("まださいたま2000", 33.0)
                - configured_main.measure_text("まださいたま2000", 33.0))
            .abs()
                < 0.01
        );
        assert!(
            (fonts.boxed.unwrap().measure_text("まださいたま2000", 33.0)
                - configured_box.measure_text("まださいたま2000", 33.0))
            .abs()
                < 0.01
        );
        assert_ne!(
            configured_main.measure_text("まださいたま2000", 33.0),
            default_main.measure_text("まださいたま2000", 33.0),
            "the custom OpenTaiko font overrides the language fallback"
        );
        std::fs::write(dir.join(".tjapocket-content.ini"), "Font=Fonts/box.ttf").unwrap();
        let selected = SkinFonts::load(&dir, &config);
        for font in [selected.main, selected.boxed] {
            assert!(
                (font.unwrap().measure_text("まださいたま2000", 33.)
                    - configured_box.measure_text("まださいたま2000", 33.))
                .abs()
                    < 0.01,
                "the user selected font overrides both source faces"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_font_paths_that_escape_the_skin_root_and_uses_local_fallback() {
        if !bundle_font("MPLUSRounded1c-Medium.ttf").is_file() {
            eprintln!("skip: bundled font is not present");
            return;
        }
        let dir = temp_skin("safe");
        std::fs::write(
            dir.join("SkinConfig.ini"),
            "Resolution=1920,1080\nFontNameJA=../private.ttf\n",
        )
        .unwrap();
        std::fs::copy(
            bundle_font("MPLUSRounded1c-Medium.ttf"),
            dir.join("Fonts/MPLUSRounded1c-Medium.ttf"),
        )
        .unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        assert!(SkinFonts::load(&dir, &config).main.is_some());
        assert_eq!(language_code("zh-Hans-CN"), "ZH");
        assert_eq!(language_code("ko_KR"), "KO");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 0.5.3 draws every line with a default font even when the skin ships no
    /// `Fonts` folder (CConfigIni.cs:1365). Pocket's matching default is the
    /// shared Noto Sans JP, so the host and the device draw the same glyphs.
    #[test]
    fn a_skin_without_fonts_falls_back_to_the_bundled_default_font() {
        if !bundle_font("NotoSansJP-Medium.ttf").is_file() {
            eprintln!("skip: bundled font is not present");
            return;
        }
        let root = std::env::temp_dir().join(format!("tjaskin_no_fonts_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("skins/testskin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(root.join("open-taiko/Fonts")).unwrap();
        std::fs::copy(
            bundle_font("NotoSansJP-Medium.ttf"),
            root.join("open-taiko/Fonts/NotoSansJP-Medium.ttf"),
        )
        .unwrap();
        std::fs::write(dir.join("SkinConfig.ini"), "Resolution=1280,720\n").unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        let fonts = SkinFonts::load(&dir, &config);
        assert!(
            fonts.main.is_some(),
            "the main text font must fall back to the bundled default"
        );
        assert!(
            fonts.boxed.is_some(),
            "the box text font must fall back to the bundled default"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Only the fallback that stands in for 0.5.3's system `FontName` takes the
    /// PC's vertical metrics; a skin that ships its own font keeps its own.
    #[test]
    fn only_the_default_fallback_takes_the_pc_line_metrics() {
        if !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/akira-nijiiro")
            .is_dir()
        {
            eprintln!("skip: akira-nijiiro skin is not present");
            return;
        }
        if !std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro")
            .is_dir()
        {
            eprintln!("skip: jpn-nijiiro skin is not present");
            return;
        }
        let skins = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins");
        let load = |name: &str| {
            let dir = skins.join(name);
            let config = SkinConfig::load(&dir).unwrap();
            SkinFonts::load(&dir, &config).main.expect("a text font")
        };
        assert_eq!(
            load("akira-nijiiro").pc_line_metrics(),
            Some(MS_UI_GOTHIC_LINE_METRICS),
            "the fontless skin uses MS UI Gothic's placement"
        );
        assert_eq!(
            load("jpn-nijiiro").pc_line_metrics(),
            None,
            "a skin with its own fonts keeps its own metrics"
        );
    }

    #[test]
    fn the_default_font_takes_the_pc_near_layout_baseline() {
        if !bundle_font("MPLUSRounded1c-Medium.ttf").is_file() {
            eprintln!("skip: bundled font is not present");
            return;
        }
        let noto = GlyphFont::from_file(&bundle_font("MPLUSRounded1c-Medium.ttf")).unwrap();
        let size = 54.6;
        assert_eq!(
            super::pc_near_text_top(&noto, 210.0, size),
            None,
            "a font with its own metrics keeps the line-box centring"
        );
        let pc = noto.with_pc_line_metrics(MS_UI_GOTHIC_LINE_METRICS);
        let top = super::pc_near_text_top(&pc, 210.0, size).unwrap();
        let baseline = top + pc.ascent(size).round();
        // CActSelect難易度選択画面.cs:119 + CPrivateFont.cs:405-412 +
        // CTexture.cs:363-365: the baked bitmap (MeasureText + 5 + 2 * edge)
        // is centred on the anchor and the baseline is winAscent below its top.
        let points = size / 1.3;
        let em = points * 96.0 / 72.0;
        let edge = (10.0 * points / 30.0).floor();
        let bitmap_height = em.ceil() + 5.0 + 2.0 * edge;
        let expected = 210.0 - bitmap_height / 2.0 + (220.0 / 256.0) * em;
        assert!(
            (baseline - expected).abs() < 0.001,
            "baseline {baseline} vs {expected}"
        );
        assert!(
            top < 210.0 - pc.line_height(size) / 2.0,
            "the PC baseline sits above the line-box centre"
        );
    }
}

#[cfg(test)]
mod tag_tests {
    use super::*;

    #[test]
    fn gradient_and_colour_tags_are_stripped_and_nested() {
        // GlyphTextLayout.cs:199-217: <g> and <c> push a style, </g> and </c> pop it.
        let runs = tag_runs("<g.#FF6E5A.#C8141E>十</g>");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "十");
        assert_eq!(runs[0].style.grad_top, Some(0xFF6E5A));
        assert_eq!(runs[0].style.grad_bottom, Some(0xC8141E));

        let runs = tag_runs("a<c.#112233.#445566>b</c>c");
        let texts: Vec<&str> = runs.iter().map(|run| run.text).collect();
        assert_eq!(texts, ["a", "b", "c"]);
        assert_eq!(runs[1].style.fore, Some(0x112233));
        assert_eq!(runs[1].style.outline, Some(0x445566));
        assert_eq!(runs[2].style.fore, None);

        // a gradient stays active inside a nested colour tag
        let runs = tag_runs("<g.#ff0000.#00ff00>a<c.#ffffff>b</c>c</g>d");
        assert_eq!(runs[1].style.grad_top, Some(0xFF0000));
        assert_eq!(runs[1].style.fore, Some(0xFFFFFF));
        assert_eq!(runs[2].style.grad_top, Some(0xFF0000));
        assert_eq!(runs[3].style.grad_top, None);
    }

    #[test]
    fn visible_text_drops_tags_but_keeps_a_lone_angle_bracket() {
        assert_eq!(tag_visible_text("<g.#ff0000.#0000ff>A</g>BC"), "ABC");
        assert_eq!(tag_visible_text("1 < 2"), "1 < 2");
        assert_eq!(tag_visible_text("<not a tag>"), "<not a tag>");
    }
}
