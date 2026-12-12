use std::path::Path;
use tja_render::font::{GlyphFont, MS_UI_GOTHIC_LINE_METRICS};
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::texture;

/// The nameplate sheet's row height. CNamePlate.tNamePlateDraw cuts every row as a fixed 220x54
/// rectangle (CNamePlate.cs:99, 171, 192, 199, 224, 252: `new RectangleF(0, n * 54, 220, 54)`), so the
/// sheet is 12 rows of 54 px and its height is not divided by a row count.
const LEGACY_ROW_HEIGHT: usize = 54;

/// The row height of a legacy nameplate sheet. The 0.5.3 sheet is 220 wide with 54 px rows
/// (LEGACY_ROW_HEIGHT). Other widths (the 0.7 "current" sheets, e.g. 330 wide) keep their own
/// row count, sheet height / 12.
fn legacy_row_height(sheet: &Texture) -> usize {
    if sheet.width == 220 {
        LEGACY_ROW_HEIGHT
    } else {
        sheet.height / 12
    }
}

pub const DEFAULT_PLAYER_PROFILE: [&str; 3] = ["初心者", "新人", "プレイヤー1"];

pub fn set_player_profile(values: [String; 3]) {
    let mut profile = nameplate_profile()
        .write()
        .unwrap_or_else(|error| error.into_inner());
    profile.title = values[0].clone();
    profile.dan = values[1].clone();
    profile.name = values[2].clone();
}

/// The player's nameplate data as OpenTaiko's `SaveFile.Data` carries it: what the nameplate ROActivity's
/// `activate` and `draw` read (CNamePlate.tNamePlateRefreshTitles).
pub fn player_nameplate() -> NameplateProfile {
    profile_snapshot()
}

/// The current player's display name, for ROActivity nameplate renderers.
pub(crate) fn current_player_name() -> String {
    profile_snapshot().name
}

/// The current player's title, for the nameplate's title slot.
pub(crate) fn current_player_title() -> String {
    profile_snapshot().title
}

/// The equipped dan's text, clear tier and gold flag (`SaveFile.data.Dan*`).
#[allow(dead_code)]
pub(crate) fn current_player_dan() -> (String, u8, bool) {
    let profile = profile_snapshot();
    (profile.dan, profile.dan_grade, profile.dan_gold)
}

/// The dan clear type on the player's nameplate: 0 = Clear, 1 = FC, 2 = AP
/// (`SaveFile.data.DanType`, the module's `dan_types` index).
pub fn set_player_dan_grade(grade: u8) {
    nameplate_profile()
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .dan_grade = grade.min(2);
}

/// One player's nameplate data, as OpenTaiko's save carries it
/// (`SaveFile.Data`: Title/TitleType/TitleRarityInt/TitleId/Dan/DanGold/DanType).
#[derive(Clone, Debug, PartialEq)]
pub struct NameplateProfile {
    pub title: String,
    pub dan: String,
    pub name: String,
    /// `TitleType`: the `Textures/Title/<n>/` plate folder.
    pub title_type: u8,
    /// `TitleRarityInt` (`HRarity.tRarityToLangInt`): 1 Common … 6 Mythical.
    /// 3+ shows 1–4 rarity stars, like the module's `implDrawRarityStars`.
    pub title_rarity: u8,
    /// `TitleId`: the equipped nameplate's catalogue key ("" = none).
    pub title_id: String,
    /// `DanType`: 0 Clear, 1 FullCombo, 2 AllPerfect.
    pub dan_grade: u8,
    pub dan_gold: bool,
    /// 0-based player slot and side, for the ring art (`1P`..`5P`, `1P_Blue`, `AI`).
    pub player: u8,
    pub side: u8,
    pub ai: bool,
}

/// A fresh OpenTaiko save's nameplate: the free "Beginner" nameplate
/// (`Nameplates.json` key "0": type 0, rarity Common → `TitleRarityInt` 1),
/// dan "新人" with a Clear ring, and the `NamePlateConfig` player name.
/// (`SaveFile.Data.Name` is "プレイヤー1"; Pocket keeps the same default so a
/// new profile looks like the PC's.)
impl Default for NameplateProfile {
    fn default() -> Self {
        Self {
            title: "初心者".into(),
            dan: "新人".into(),
            name: "プレイヤー1".into(),
            title_type: 0,
            title_rarity: 1,
            title_id: "0".into(),
            dan_grade: 0,
            dan_gold: false,
            player: 0,
            side: 0,
            ai: false,
        }
    }
}

static PLAYER_NAMEPLATE: std::sync::OnceLock<std::sync::RwLock<NameplateProfile>> =
    std::sync::OnceLock::new();

fn nameplate_profile() -> &'static std::sync::RwLock<NameplateProfile> {
    PLAYER_NAMEPLATE.get_or_init(|| std::sync::RwLock::new(NameplateProfile::default()))
}

fn profile_snapshot() -> NameplateProfile {
    nameplate_profile()
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// The equipped nameplate's catalogue data (`TitleType`, `TitleRarityInt`,
/// `TitleId`).  The Android profile editor only stores the three texts, so
/// these default to the free "Beginner" plate until a save/catalogue supplies
/// them; existing user data is unaffected.  The app reaches it through
/// `crate::nameplate` once the crate root re-exports it.
#[allow(dead_code)]
pub fn set_player_nameplate_details(title_type: u8, rarity: u8, nameplate_id: &str) {
    let mut profile = nameplate_profile()
        .write()
        .unwrap_or_else(|error| error.into_inner());
    profile.title_type = title_type;
    profile.title_rarity = rarity.clamp(1, 6);
    profile.title_id = nameplate_id.to_owned();
}

/// Which ring art and side the nameplate draws (`info.PlayerSide`).
#[allow(dead_code)]
pub fn set_player_nameplate_ring(player: u8, side: u8, ai: bool) {
    let mut profile = nameplate_profile()
        .write()
        .unwrap_or_else(|error| error.into_inner());
    profile.player = player.min(4);
    profile.side = side.min(1);
    profile.ai = ai;
}

#[allow(dead_code)]
pub fn set_player_dan_gold(gold: bool) {
    nameplate_profile()
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .dan_gold = gold;
}

/// `tSetNameplateDan`: the dan text shown on the plate (the result's grade
/// change equips it, as on the PC).
pub fn set_player_dan_text(text: &str) {
    nameplate_profile()
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .dan = text.to_owned();
}

/// The small SimpleStyle module shared by song select, difficulty, and game.
/// Loading it separately avoids decoding every gameplay texture for menus.
/// The skin's player nameplate for a host that draws it outside this crate (the Lua `NAMEPLATE` table).
/// It owns the artwork and the main font its name text uses; the profile it draws is the one the
/// hand-written screens use (`set_player_profile` and the `set_player_nameplate_*` setters).
pub struct PlayerNameplate {
    skin: NameplateSkin,
    font: std::cell::RefCell<Option<GlyphFont>>,
}

impl PlayerNameplate {
    /// `None` when the skin ships no nameplate artwork.
    pub fn load(dir: &Path, config: &SkinConfig) -> Option<PlayerNameplate> {
        if !NameplateSkin::exists(dir, config) {
            return None;
        }
        Some(PlayerNameplate {
            skin: NameplateSkin::load(dir, config),
            font: std::cell::RefCell::new(crate::fonts::SkinFonts::load(dir, config).main),
        })
    }

    /// Draws at the skin's logical position `(x, y)` with `opacity` 0..1; `now_ms` is the module clock.
    pub fn draw(&self, frame: &mut Frame, x: f32, y: f32, opacity: f32, now_ms: f64) {
        let mut font = self.font.borrow_mut();
        self.skin
            .draw_with_opacity(frame, 1.0, x, y, font.as_mut(), opacity, now_ms);
    }
}

/// One CPrivateFastFont line of CNamePlate (`tNamePlateRefreshTitles`), placed and shrunk the way its bitmap is.
struct LegacyLine<'a> {
    text: &'a str,
    /// The bitmap's centre in skin units (`t2D拡大率考慮中央基準描画`).
    centre: (f32, f32),
    /// CPrivateFont's `pt`; the em is `pt * 96 / 72` px (CPrivateFont.cs:145).
    points: i32,
    /// `nEdgePt`, the edge pen's width. The bitmap pads it on both sides, and the stroke reaches half of it outside.
    edge: i32,
    /// The bitmap's maximum width in skin units (0 = none).
    max_width: f32,
    fill: u32,
    /// Edge colour; alpha 0 = no stroke.
    outline: u32,
    /// DrawPrivateFont_E (the name): LineAlignment.Far, so the line sits at the bottom of its bitmap.
    bottom_line: bool,
    /// `vc拡大縮小倍率.X = .Y` (the title): the whole bitmap shrinks uniformly, height included.
    uniform: bool,
}

/// CNamePlate's bitmap text. The bitmap is the measured ink plus `10 + 2 * edge` px (CPrivateFont.cs:316,
/// 320; `stringSize.Width += 10`), and it is scaled only when that whole width reaches `max_width`
/// (CNamePlate.cs:128-166, 205-247). Its ink stays centred on `centre`.
///
/// The vertical placement is GDI+'s: `GraphicsPath.AddString` with `LineAlignment.Far` puts the line
/// box's bottom on the layout rectangle's bottom, so the baseline is
/// `r.bottom - GetLineSpacing + GetCellAscent`. GDI+ takes the cell ascent from OS/2 winAscent and the
/// line spacing from hhea (ascender - descender + line gap). `TextRenderer.MeasureText` returns
/// `ceil(winAscent + winDescent)`, which is the height the bitmap is built from.
/// These are MS UI Gothic's values (the `FontName` default, CConfigIni.cs:1365): unitsPerEm 256,
/// winAscent 220, winDescent 36, line spacing 256 (1.0 em), shared with the other PC text
/// placement through [`MS_UI_GOTHIC_LINE_METRICS`].
/// The ratios a font file gives GDI+: the hhea ascent (the glyph origin `GlyphFont` bakes), the OS/2
/// winAscent (GDI+'s cell ascent) and the hhea line spacing (ascender - descender + line gap).
#[derive(Clone, Copy)]
struct FontRatios {
    hhea_ascent: f32,
    win_ascent: f32,
    win_descent: f32,
    line_spacing: f32,
}

/// Read once per font file; a font without a file falls back to MS UI Gothic's constants.
/// When the face stands in for the PC default, the PC's win/line metrics replace the
/// face's, while `hhea_ascent` stays the face's (it is where `GlyphFont` puts the glyph
/// origin, font.rs:531-536).
fn font_ratios(font: &GlyphFont) -> Option<FontRatios> {
    let ratios = real_font_ratios(font);
    match font.pc_line_metrics() {
        Some((ascent, descent, spacing)) => Some(FontRatios {
            hhea_ascent: ratios.map_or(MS_UI_GOTHIC_LINE_METRICS.0, |r| r.hhea_ascent),
            win_ascent: ascent,
            win_descent: descent,
            line_spacing: spacing,
        }),
        None => ratios,
    }
}

fn real_font_ratios(font: &GlyphFont) -> Option<FontRatios> {
    static RATIOS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Option<FontRatios>>>,
    > = std::sync::OnceLock::new();
    let path = font.source_path()?;
    let mut cache = RATIOS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    *cache.entry(path.to_owned()).or_insert_with(|| {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| font_ratios_from_bytes(&bytes))
    })
}

/// The baseline offset GlyphFont uses for `size` px: the font's hhea ascender, rounded (font.rs:531-536,
/// `origin_y = ascent.round()`). A font without a file takes its share of the body height.
fn pocket_ascent(font: &GlyphFont, size: f32) -> f32 {
    match font_ratios(font) {
        Some(ratios) => size * ratios.hhea_ascent,
        None => {
            let (ascent, descent, _) = MS_UI_GOTHIC_LINE_METRICS;
            font.body_height(size) * ascent / (ascent + descent)
        }
    }
}

/// hhea/OS/2/head ratios of a TTF/OTF file (the first face of a TTC).
fn font_ratios_from_bytes(bytes: &[u8]) -> Option<FontRatios> {
    let u16_at = |at: usize| Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let i16_at =
        |at: usize| Some(i16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?) as f32);
    let u32_at =
        |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
    let base = if bytes.get(0..4)? == b"ttcf" {
        u32_at(12)?
    } else {
        0
    };
    let mut hhea = None;
    let mut head = None;
    let mut os2 = None;
    for index in 0..u16_at(base + 4)? as usize {
        let record = base + 12 + 16 * index;
        let tag = bytes.get(record..record + 4)?;
        if tag == b"hhea" {
            hhea = Some(u32_at(record + 8)?);
        } else if tag == b"head" {
            head = Some(u32_at(record + 8)?);
        } else if tag == b"OS/2" {
            os2 = Some(u32_at(record + 8)?);
        }
    }
    let units = u16_at(head? + 18)? as f32;
    if units <= 0.0 {
        return None;
    }
    let hhea = hhea?;
    let ascender = i16_at(hhea + 4)?;
    let descender = i16_at(hhea + 6)?;
    let line_gap = i16_at(hhea + 8)?;
    let win_ascent = os2
        .and_then(|at| u16_at(at + 74))
        .map_or(ascender, f32::from);
    let win_descent = os2
        .and_then(|at| u16_at(at + 76))
        .map_or(-descender, f32::from);
    Some(FontRatios {
        hhea_ascent: ascender / units,
        win_ascent: win_ascent / units,
        win_descent: win_descent / units,
        line_spacing: (ascender - descender + line_gap) / units,
    })
}

/// The name line's centre (relative to the plate), max width and point size for
/// each state, from CNamePlate.cs:205-247.
///
/// 0.5.3 cannot reach an empty title with a dan: the Heya title list always
/// starts with "初心者" (CStageHeya.cs:99, 573). Pocket lets the user save an
/// empty title (user decision), so that state is mapped to the bTitle branch
/// (:229-243) with an empty title string: the dan keeps (69,44) and the name
/// uses (144,44) at 12 pt. Without this mapping the name used the no-dan centre
/// (121,36) at 15 pt and the two ink boxes overlapped.
fn legacy_name_layout(has_title: bool, has_dan: bool) -> ((f32, f32), f32, i32) {
    match (has_title, has_dan) {
        (true, true) | (false, true) => ((144.0, 44.0), 120.0, 12),
        (true, false) => ((121.0, 44.0), 220.0, 12),
        (false, false) => ((121.0, 36.0), 220.0, 15),
    }
}

fn draw_legacy_line(font: &mut GlyphFont, frame: &mut Frame, gs: f32, line: LegacyLine) {
    if line.text.is_empty() {
        return;
    }
    // CPrivateFont draws the bitmap at 1x: em = pt * 96 / 72 px (CPrivateFont.cs:145).
    let em = line.points as f32 * 96.0 / 72.0;
    // GDI+'s cell ascent (OS/2 winAscent) and line spacing (hhea), as ratios of the em. MS UI Gothic's
    // constants stand in for a font without a file.
    let ratios = font_ratios(font);
    let (pc_ascent, pc_descent, _) = MS_UI_GOTHIC_LINE_METRICS;
    let win_ascent = ratios.map_or(pc_ascent, |r| r.win_ascent) * em;
    let line_spacing = ratios.map_or(1.0, |r| r.line_spacing) * em;
    // `TextRenderer.MeasureText` height: ceil(winAscent + winDescent), the font's GDI cell height.
    let measure_height =
        (ratios.map_or(pc_ascent + pc_descent, |r| r.win_ascent + r.win_descent) * em).ceil();
    let edge = line.edge as f32;
    // The ink in 1x px. The loaded font's advances stand in for GDI's.
    let ink = font.measure_text(line.text, em * gs) / gs;
    // `stringSize.Width += 10`, plus the edge pad on both sides (CPrivateFont.cs:316,320).
    let width = ink + 10.0 + 2.0 * edge;
    // `stringSize.Height += 5`, plus the edge pad. The name's bitmap (DrawPrivateFont_E) pads 3 edges and its
    // line is bottom-aligned: it starts 5 + 2 edges down.
    let (edge_pad, textured) = if line.bottom_line {
        (3.0 * edge, true)
    } else {
        (2.0 * edge, false)
    };
    let height = measure_height + 5.0 + edge_pad;
    let scale = if line.max_width > 0.0 && width >= line.max_width {
        line.max_width / width
    } else {
        1.0
    };
    let (vertical, squish, draw_em) = if line.uniform {
        (scale, 1.0, em * scale)
    } else {
        (1.0, scale, em)
    };
    // The PC baseline: the bitmap's top (its centre less half its height), then AddString's line
    // placement. Far (name, dan) puts the line box's bottom on the layout rectangle's bottom; Near
    // (title) puts its top on top.
    let baseline_in_bitmap = if textured {
        5.0 + 2.0 * edge + win_ascent + (measure_height - line_spacing)
    } else {
        win_ascent
    };
    let baseline = (line.centre.1 - height * vertical / 2.0 + baseline_in_bitmap * vertical) * gs;
    let size = draw_em * gs;
    let top = baseline - pocket_ascent(font, size).round();
    let pen_x = line.centre.0 * gs - ink * scale * gs / 2.0;
    let radius = if (line.outline >> 24) != 0 {
        edge / 2.0 * vertical * gs
    } else {
        0.0
    };
    let outline = if radius > 0.0 { line.outline } else { 0 };
    font.draw_string_texture_text_scaled(
        frame, line.text, pen_x, top, size, squish, line.fill, outline, radius,
    );
}

pub(crate) struct NameplateSkin {
    legacy_sheet: Option<Texture>,
    legacy_title: Option<Texture>,
    base: Option<Texture>,
    player: Option<std::sync::Arc<Texture>>,
    title_plate: Option<Texture>,
    dan_base: Option<Texture>,
    dan_title: Option<Texture>,
    dan_gradation: [Option<Texture>; 3],
    module_scale: f32,
    position: (f32, f32),
    title_offset: (f32, f32),
    dan_offset: (f32, f32),
    name_offset: (f32, f32),
    title_font_size: f32,
    dan_font_size: f32,
    name_font_size: f32,
    name_normal: ((f32, f32), f32, f32),
    name_with_title: ((f32, f32), f32, f32),
    text_widths: [f32; 3],
    title_plate_offset: (f32, f32),
    text_colors: Option<(u32, u32)>,
    text_outline_scale: f32,
    /// `Font_Edge_Ratio` (CSkin.cs:3031, default 30): the title's edge pen is `10 * pt / ratio` px.
    font_edge_ratio: i32,
    /// The module's Config/layout.json and animation.json (draw-time data).
    layout: serde_json::Value,
    animation: serde_json::Value,
    /// Textures loaded on demand from the module folder (title plates for the
    /// equipped type, rarity stars, badges, flash art).
    module_dir: std::path::PathBuf,
    extra: std::cell::RefCell<std::collections::HashMap<String, Option<std::sync::Arc<Texture>>>>,
}

impl NameplateSkin {
    fn modern_module(dir: &Path) -> Option<std::path::PathBuf> {
        let module = dir.join("Modules/ROActivities/nameplate");
        module.join("Textures/Base.png").is_file().then_some(module)
    }

    /// A 0.5 skin (`TjaPocket_SkinFormat=opentaiko-0.5`) reads Graphics/ only: the 0.7 `Modules/` layout is
    /// not its nameplate (CNamePlate.cs draws NamePlate.png and the NamePlate_* keys).
    pub(crate) fn exists(dir: &Path, config: &SkinConfig) -> bool {
        if config.format() == crate::config::SkinFormat::OpenTaiko05 {
            return dir.join("Graphics/NamePlate.png").is_file();
        }
        Self::modern_module(dir).is_some()
            || dir.join("Modules/NamePlate/Textures/Base.png").is_file()
            || dir.join("Graphics/NamePlate.png").is_file()
    }

    pub(crate) fn base_width(&self) -> Option<f32> {
        self.legacy_sheet
            .as_ref()
            .map(|texture| texture.width as f32)
            .or_else(|| {
                self.base
                    .as_ref()
                    .map(|texture| texture.width as f32 * self.module_scale)
            })
    }

    pub(crate) fn load(dir: &Path, config: &SkinConfig) -> Self {
        let legacy_format = config.format() == crate::config::SkinFormat::OpenTaiko05;
        let modern = (!legacy_format).then(|| Self::modern_module(dir)).flatten();
        let local_module = modern.as_ref().map_or_else(
            || dir.join("Modules/NamePlate/Textures"),
            |root| root.join("Textures"),
        );
        // Missing skin art remains missing. Shared characters/fonts/sounds
        // have their own explicit selectors; nameplate images do not.
        let module_scale = 1.0;
        let value = |key: &str| config.get(key).map(|value| (value, 1.0));
        let pair = |key: &str, default: (f32, f32)| {
            let (raw, scale) = value(key).unwrap_or(("", module_scale));
            let mut parts = raw
                .split(',')
                .filter_map(|value| value.trim().parse::<f32>().ok());
            (
                parts.next().unwrap_or(default.0) * scale,
                parts.next().unwrap_or(default.1) * scale,
            )
        };
        let single = |key: &str, default: f32| {
            value(key)
                .and_then(|(value, scale)| {
                    value
                        .split(',')
                        .next()
                        .and_then(|value| value.trim().parse::<f32>().ok())
                        .map(|value| value * scale)
                })
                .unwrap_or(default * module_scale)
        };
        let local_sheet = texture::from_file(&dir.join("Graphics/NamePlate.png")).ok();
        // Nameplate layout is independent of the character/game skin version.
        let legacy = legacy_format
            || (modern.is_none()
                && local_sheet.is_some()
                && !local_module.join("Base.png").is_file());
        // A 0.5 skin has no module textures: the 0.7 Modules/ folder is not read.
        let module_texture = |name: &str| {
            (!legacy_format)
                .then(|| texture::from_file(&local_module.join(name)).ok())
                .flatten()
        };
        // Current OpenTaiko's Lua nameplate reads its own Config.json, not
        // the legacy NamePlate_* INI keys. Use the config belonging to the
        // same module as the textures, including its resolution conversion.
        let json = (!legacy)
            .then(|| {
                texture::skin_json(&modern.as_ref().map_or_else(
                    || dir.join("Modules/NamePlate/Config.json"),
                    |root| root.join("Config/layout.json"),
                ))
            })
            .flatten();
        let number = |section: &str, key: &str, fallback: f32| {
            json.as_ref()
                .and_then(|v| {
                    let section = v.get(section)?;
                    section
                        .get(key)
                        .or_else(|| {
                            (key == "maxsize")
                                .then(|| section.get("max_size"))
                                .flatten()
                        })?
                        .as_f64()
                })
                .filter(|v| v.is_finite())
                .map_or(fallback, |v| v as f32 * module_scale)
        };
        let offset = |section: &str, fallback: (f32, f32)| {
            (
                number(section, "offset_x", fallback.0),
                number(section, "offset_y", fallback.1),
            )
        };
        let base = module_texture("Base.png");
        let plate_scale = if legacy {
            local_sheet
                .as_ref()
                .map_or(220.0 / 330.0, |t| t.width as f32 / 330.0)
        } else {
            base.as_ref()
                .map_or(module_scale, |t| t.width as f32 * module_scale / 330.0)
        };
        let text_width = |key: &str, fallback: f32| {
            value(key)
                .and_then(|(raw, scale)| raw.parse::<f32>().ok().map(|v| v * scale))
                .unwrap_or(fallback * plate_scale)
        };
        Self {
            legacy_sheet: if legacy { local_sheet } else { None },
            legacy_title: legacy
                .then(|| {
                    texture::from_file(&dir.join("Graphics/9_NamePlateEffect/Title/0/0.png")).ok()
                })
                .flatten(),
            base,
            player: module_texture("1P.png").map(std::sync::Arc::new),
            title_plate: module_texture("Title/0/0.png"),
            dan_base: module_texture("Dan_Base.png"),
            dan_title: module_texture("Title_Dan/0.png"),
            dan_gradation: ["Clear", "FC", "AP"]
                .map(|name| module_texture(&format!("Dan_{name}.png"))),
            module_scale,
            position: (
                single("Game_Taiko_NamePlate_X", 0.0),
                single("Game_Taiko_NamePlate_Y", 445.0),
            ),
            title_offset: offset("text_title", pair("NamePlate_Title_Offset", (186.0, 33.0))),
            dan_offset: offset("text_dan", pair("NamePlate_Dan_Offset", (103.0, 66.0))),
            name_offset: offset(
                "text_name_full",
                pair("NamePlate_Name_Offset_Full", (216.0, 66.0)),
            ),
            title_font_size: number(
                "font_title",
                "size",
                single("NamePlate_Font_Title_Size", 16.0),
            ),
            dan_font_size: number("font_dan", "size", single("NamePlate_Font_Dan_Size", 18.0)),
            name_font_size: number(
                "font_name_full",
                "size",
                single("NamePlate_Font_Name_Size_WithTitle", 18.0),
            ),
            name_normal: (
                offset(
                    "text_name_normal",
                    pair("NamePlate_Name_Offset_Normal", (181.0, 54.0)),
                ),
                number(
                    "font_name_normal",
                    "size",
                    single("NamePlate_Font_Name_Size_Normal", 22.0),
                ),
                number(
                    "font_name_normal",
                    "maxsize",
                    text_width(
                        "NamePlate_Name_Width_Normal",
                        if legacy { 330.0 } else { 240.0 },
                    ),
                ),
            ),
            name_with_title: (
                offset(
                    "text_name_withtitle",
                    pair("NamePlate_Name_Offset_WithTitle", (181.0, 66.0)),
                ),
                number(
                    "font_name_withtitle",
                    "size",
                    single("NamePlate_Font_Name_Size_WithTitle", 18.0),
                ),
                number(
                    "font_name_withtitle",
                    "maxsize",
                    text_width(
                        "NamePlate_Name_Width_Normal",
                        if legacy { 330.0 } else { 240.0 },
                    ),
                ),
            ),
            text_widths: [
                number(
                    "font_title",
                    "maxsize",
                    text_width("NamePlate_Title_Width", 240.0),
                ),
                number(
                    "font_dan",
                    "maxsize",
                    text_width("NamePlate_Dan_Width", 100.0),
                ),
                number(
                    "font_name_full",
                    "maxsize",
                    text_width("NamePlate_Name_Width_Full", 180.0),
                ),
            ],
            title_plate_offset: offset("title_plate", (-3.0 * module_scale, -3.0 * module_scale)),
            text_colors: config
                .get("Text_ForeColor")
                .map(|_| config.text_colors((0xFFFFFFFF, 0xFF000000))),
            text_outline_scale: config.text_outline_scale(),
            font_edge_ratio: config
                .get("Font_Edge_Ratio")
                .and_then(|value| value.trim().parse::<i32>().ok())
                .filter(|ratio| *ratio > 0)
                .unwrap_or(30),
            layout: json.clone().unwrap_or(serde_json::Value::Null),
            animation: modern
                .as_ref()
                .and_then(|root| texture::skin_json(&root.join("Config/animation.json")))
                .unwrap_or(serde_json::Value::Null),
            module_dir: local_module,
            extra: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }

    /// A module texture by its path relative to `Textures/`, decoded once.
    fn extra(&self, name: &str) -> Option<std::sync::Arc<Texture>> {
        if let Some(hit) = self.extra.borrow().get(name) {
            return hit.clone();
        }
        let texture = texture::from_file(&self.module_dir.join(name))
            .ok()
            .map(std::sync::Arc::new);
        self.extra
            .borrow_mut()
            .insert(name.to_owned(), texture.clone());
        texture
    }

    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
    ) {
        self.draw_animated(frame, gs, x, y, font, 0.0);
    }

    /// The same nameplate with the module's animation clock (title plate
    /// cycling, the flash effect and the rarity stars' glitter).
    pub(crate) fn draw_animated(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
        now_ms: f64,
    ) {
        let profile = profile_snapshot();
        self.draw_profile_at(frame, gs, x, y, font, &profile, 1.0, now_ms);
    }

    /// Draw with an explicit opacity, for the screens that fade a nameplate.
    #[allow(dead_code)]
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_with_opacity(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
        opacity: f32,
        now_ms: f64,
    ) {
        let profile = profile_snapshot();
        self.draw_profile_at(frame, gs, x, y, font, &profile, opacity, now_ms);
    }

    #[cfg(test)]
    fn draw_profile(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
        values: &[String; 3],
    ) {
        let base = profile_snapshot();
        let profile = NameplateProfile {
            title: values[0].clone(),
            dan: values[1].clone(),
            name: values[2].clone(),
            ..base
        };
        self.draw_profile_at(frame, gs, x, y, font, &profile, 1.0, 0.0);
    }

    fn json_f64(&self, section: &serde_json::Value, key: &str, default: f64) -> f64 {
        section
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(default)
    }

    /// `titleplate_counter`: `title_cycles_per_s` turns per second, wrapped.
    fn title_counter(&self, now_ms: f64) -> f32 {
        let cycles = self.json_f64(&self.animation, "title_cycles_per_s", 3.3);
        ((now_ms / 1000.0 * cycles).rem_euclid(1.0)) as f32
    }

    /// `namePlateEffect_counter`: the flash loop at 60 frames per second.
    fn effect_counter(&self, now_ms: f64) -> f32 {
        let loop_frames = self
            .json_f64(&self.animation["flash"], "loop_frames", 120.0)
            .max(1.0);
        ((now_ms / 1000.0 * 60.0).rem_euclid(loop_frames)) as f32
    }

    fn blit_texture(
        &self,
        frame: &mut Frame,
        gs: f32,
        texture: &Texture,
        x: f32,
        y: f32,
        opacity: f32,
    ) {
        texture.blit_with_opacity(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            x * gs,
            y * gs,
            texture.width as f32 * gs * self.module_scale,
            texture.height as f32 * gs * self.module_scale,
            opacity,
        );
    }

    fn blit_extra(
        &self,
        frame: &mut Frame,
        gs: f32,
        name: &str,
        x: f32,
        y: f32,
        opacity: f32,
    ) -> bool {
        let Some(texture) = self.extra(name) else {
            return false;
        };
        self.blit_texture(frame, gs, &texture, x, y, opacity);
        true
    }

    /// `implDrawTitlePlate`: the equipped title type's plate, cycling its frames.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    fn draw_title_plate(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        profile: &NameplateProfile,
        counter: f32,
        opacity: f32,
    ) {
        let key = profile.title_type.to_string();
        let titles = &self.layout["titles"];
        let frames = titles
            .get(&key)
            .map(|section| self.json_f64(section, "frame_count", 0.0))
            .unwrap_or(0.0)
            .max(0.0) as usize
            + 1;
        let index = (1.0 + (counter * (frames.saturating_sub(1)) as f32).ceil())
            .clamp(1.0, frames as f32) as usize;
        if profile.title_type == 0 && index == 1 {
            if let Some(plate) = &self.title_plate {
                self.blit_texture(
                    frame,
                    gs,
                    plate,
                    x + self.title_plate_offset.0,
                    y + self.title_plate_offset.1,
                    opacity,
                );
                return;
            }
        }
        let name = format!("Title/{}/{}.png", profile.title_type, index - 1);
        self.blit_extra(
            frame,
            gs,
            &name,
            x + self.title_plate_offset.0,
            y + self.title_plate_offset.1,
            opacity,
        );
    }

    /// `implDrawRarityStars`: the rarity overlay with its additive shine
    /// patches and the two glints that blink beside each star.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    fn draw_rarity_stars(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        profile: &NameplateProfile,
        counter: f32,
        now_ms: f64,
        opacity: f32,
    ) {
        let stars: usize = match profile.title_rarity {
            3 => 1,
            4 => 2,
            5 => 3,
            6.. => 4,
            _ => 0,
        };
        if stars == 0 {
            return;
        }
        let folder = stars;
        let key = folder.to_string();
        let star_layout = &self.layout["rarity_stars"];
        let frames = self.layout["stars"]
            .get(&key)
            .map(|section| self.json_f64(section, "frame_count", 0.0))
            .unwrap_or(0.0)
            .max(0.0) as usize
            + 1;
        let index = (1.0 + (counter * (frames.saturating_sub(1)) as f32).ceil())
            .clamp(1.0, frames as f32) as usize;
        let name = format!("Stars/{folder}/{}.png", index - 1);
        let Some(texture) = self.extra(&name) else {
            return;
        };
        let offset_y = self.json_f64(star_layout, "offset_y", -20.0) as f32;
        let ox = x + self.title_plate_offset.0;
        let oy = y + self.title_plate_offset.1 + offset_y;
        texture.blit_with_opacity(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            ox * gs,
            oy * gs,
            texture.width as f32 * gs * self.module_scale,
            texture.height as f32 * gs * self.module_scale,
            opacity,
        );
        let Some(spots) = star_layout["spots"]
            .get((stars.min(3)).saturating_sub(1))
            .and_then(serde_json::Value::as_array)
            .cloned()
        else {
            return;
        };
        let shine_period = self.json_f64(&self.animation["rarity_stars"], "shine_period_ms", 900.0);
        let shine_opacity =
            self.json_f64(&self.animation["rarity_stars"], "shine_opacity", 0.45) as f32;
        let shine_step = self.json_f64(&self.animation["rarity_stars"], "shine_phase_step", 1.3);
        let glint_period =
            self.json_f64(&self.animation["rarity_stars"], "glint_period_ms", 1500.0);
        let glint_opacity =
            self.json_f64(&self.animation["rarity_stars"], "glint_opacity", 0.95) as f32;
        let glint_step = self.json_f64(&self.animation["rarity_stars"], "glint_phase_step", 0.37);
        let pair_phase = self.json_f64(&self.animation["rarity_stars"], "glint_pair_phase", 0.5);
        let turn_deg =
            self.json_f64(&self.animation["rarity_stars"], "glint_turn_deg", 90.0) as f32;
        let min_scale =
            self.json_f64(&self.animation["rarity_stars"], "glint_min_scale", 0.6) as f32;
        let grow = self.json_f64(&self.animation["rarity_stars"], "glint_scale_grow", 0.6) as f32;
        let min_blink = self.json_f64(&self.animation["rarity_stars"], "glint_min_blink", 0.02);
        let padding = self.json_f64(star_layout, "spot_padding", 5.0) as f32;
        let base_w = self.json_f64(star_layout, "glint_base_w", 31.0) as f32;
        let glints: Vec<(f32, f32)> = star_layout["glint_offsets"]
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|pair| {
                        let pair = pair.as_array()?;
                        Some((
                            pair.first()?.as_f64()? as f32,
                            pair.get(1)?.as_f64()? as f32,
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let t = (now_ms / 1000.0) % 45.0;
        let star_glint = self.extra("Stars/glint.png");
        for (index, spot) in spots.iter().enumerate() {
            let Some(spot) = spot.as_array().filter(|values| values.len() >= 3) else {
                continue;
            };
            let sx = spot[0].as_f64().unwrap_or(0.0) as f32;
            let sy = spot[1].as_f64().unwrap_or(0.0) as f32;
            let width = spot[2].as_f64().unwrap_or(0.0) as f32;
            let rotation = spot
                .get(3)
                .and_then(serde_json::Value::as_f64)
                .unwrap_or(0.0) as f32;
            let shine = 0.5
                + 0.5
                    * (2.0 * std::f64::consts::PI * t / shine_period + index as f64 * shine_step)
                        .sin() as f32;
            let half = (width / 2.0).floor() + padding;
            let clip_x = sx - half;
            let clip_y = (sy - half).max(0.0);
            texture.blit_with_opacity_tint_blend(
                frame,
                clip_x.max(0.0) as usize,
                clip_y as usize,
                (2.0 * half) as usize,
                (2.0 * half) as usize,
                (ox + clip_x) * gs,
                (oy + clip_y) * gs,
                2.0 * half * gs,
                2.0 * half * gs,
                opacity * shine_opacity * shine,
                None,
                tja_render::BlendMode::Add,
            );
            if let Some(glint) = &star_glint {
                let k = width / base_w.max(1.0);
                let rot = rotation.to_radians();
                let (cos_r, sin_r) = (rot.cos(), rot.sin());
                for (pair, (off_x, off_y)) in glints.iter().enumerate() {
                    let phase =
                        ((t / glint_period + index as f64 * glint_step + pair as f64 * pair_phase)
                            .rem_euclid(1.0)) as f32;
                    let mut blink = (phase * std::f32::consts::PI).sin();
                    blink = blink * blink * blink;
                    if blink as f64 <= min_blink {
                        continue;
                    }
                    let dx = (off_x * cos_r - off_y * sin_r) * k;
                    let dy = (off_x * sin_r + off_y * cos_r) * k;
                    let scale = (min_scale + grow * blink) * k;
                    glint.blit_rotated_linear(
                        frame,
                        0,
                        0,
                        glint.width,
                        glint.height,
                        (ox + sx + dx) * gs,
                        (oy + sy + dy) * gs,
                        glint.width as f32 * scale * gs,
                        glint.height as f32 * scale * gs,
                        rotation + phase * turn_deg,
                        opacity * glint_opacity * blink,
                        None,
                        tja_render::BlendMode::Add,
                    );
                }
            }
        }
    }

    /// `implDrawBadges`: the achievement or team-member badge for a nameplate id.
    fn draw_badges(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        profile: &NameplateProfile,
        opacity: f32,
    ) {
        const ACHIEVEMENT: [&str; 20] = [
            "134", "135", "136", "78", "66", "71", "44", "11", "215", "218", "220", "225", "229",
            "234", "239", "246", "251", "256", "260", "292",
        ];
        const TEAM_MEMBER: [&str; 1] = ["291"];
        let id = profile.title_id.as_str();
        let badge = if ACHIEVEMENT.contains(&id) {
            "Badges/0.png"
        } else if TEAM_MEMBER.contains(&id) {
            "Badges/1.png"
        } else {
            return;
        };
        self.blit_extra(
            frame,
            gs,
            badge,
            x + self.title_plate_offset.0,
            y + self.title_plate_offset.1,
            opacity,
        );
    }

    /// `implDrawTitleEffect`: the "flash" star burst over a flash title plate.
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    fn draw_title_effect(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        profile: &NameplateProfile,
        now_ms: f64,
        opacity: f32,
    ) {
        let key = profile.title_type.to_string();
        let effect = self.layout["titles"]
            .get(&key)
            .and_then(|section| section.get("effect"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("none");
        if effect != "flash" {
            return;
        }
        let counter = self.effect_counter(now_ms);
        let flash = &self.animation["flash"];
        let res_x = 1920.0 / 1280.0;
        let res_y = 1080.0 / 720.0;
        let mut small_used = false;
        if let Some(entries) = flash["stars"].as_array() {
            for entry in entries {
                let from = self.json_f64(entry, "from", 0.0) as f32;
                let to = self.json_f64(entry, "to", 0.0) as f32;
                if counter < from || counter > to {
                    continue;
                }
                let scale = self.json_f64(entry, "scale", 1.0) as f32;
                let fade = entry.get("fade_frames").and_then(serde_json::Value::as_f64);
                let scale = match fade {
                    Some(fade) => scale - ((counter - from) / fade as f32 * scale),
                    None => scale,
                };
                let sx = self.json_f64(entry, "x", 0.0) as f32 * res_x as f32;
                let sy = match entry.get("y_px").and_then(serde_json::Value::as_f64) {
                    Some(px) => px as f32,
                    None => self.json_f64(entry, "y", 0.0) as f32 * res_y as f32,
                };
                let Some(texture) = self.extra(&format!("Title/{}/Small.png", profile.title_type))
                else {
                    continue;
                };
                small_used = true;
                texture.blit_with_opacity(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x * gs + sx,
                    y * gs + sy,
                    texture.width as f32 * scale * gs,
                    texture.height as f32 * scale * gs,
                    opacity,
                );
            }
        }
        let _ = small_used;
        let slash = &flash["slash"];
        let from = self.json_f64(slash, "from", 0.0) as f32;
        let to = self.json_f64(slash, "to", 0.0) as f32;
        if counter >= from && counter <= to {
            if let Some(texture) = self.extra("Shines/Slash.png") {
                let travel = self.json_f64(slash, "travel_x", 150.0) as f32;
                let frames = self.json_f64(slash, "travel_frames", 27.0) as f32;
                let start_opacity = self.json_f64(slash, "start_opacity", 1400.0) as f32;
                let drop = self.json_f64(slash, "opacity_drop_per_frame", 50.0) as f32;
                let sy = self.json_f64(slash, "y", 7.0) as f32 * res_y as f32;
                let sx = (((counter - from) * (travel / frames)) * res_x as f32).floor();
                let alpha = ((start_opacity - (counter - from) * drop) / 255.0).min(1.0);
                texture.blit_with_opacity(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x * gs + sx,
                    y * gs + sy.floor(),
                    texture.width as f32 * gs,
                    texture.height as f32 * gs,
                    alpha.max(0.0) * opacity,
                );
            }
        }
        let big = &flash["big_star"];
        let from = self.json_f64(big, "from", 0.0) as f32;
        let to = self.json_f64(big, "to", 0.0) as f32;
        let grow_until = self.json_f64(big, "grow_until", 0.0) as f32;
        if counter < from || counter > to {
            return;
        }
        let Some(texture) = self.extra(&format!("Title/{}/Big.png", profile.title_type)) else {
            return;
        };
        let (scale, alpha) = if counter < grow_until {
            let grow_frames = self.json_f64(big, "grow_frames", 1.0) as f32;
            ((counter - from) / grow_frames.max(1.0), 1.0)
        } else {
            let fade = self.json_f64(big, "fade_per_frame", 31.875) as f32;
            (1.0, (255.0 - (counter - grow_until) * fade) / 255.0)
        };
        let cx = x * gs + self.json_f64(big, "x", 0.0) as f32 * res_x as f32;
        let cy = y * gs + self.json_f64(big, "y", 0.0) as f32 * res_y as f32;
        texture.blit_with_opacity(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            cx - texture.width as f32 * scale * gs / 2.0,
            cy - texture.height as f32 * scale * gs / 2.0,
            texture.width as f32 * scale * gs,
            texture.height as f32 * scale * gs,
            alpha.max(0.0) * opacity,
        );
    }

    /// `implDrawPlayerRing`: 1P_Blue on the right side, AI in AI battles.
    fn player_ring(&self, profile: &NameplateProfile) -> Option<std::sync::Arc<Texture>> {
        if profile.ai {
            self.extra("AI.png")
        } else if profile.side == 1 {
            self.extra("1P_Blue.png")
        } else if profile.player == 0 {
            self.player.clone().or_else(|| self.extra("1P.png"))
        } else {
            self.extra(&format!("{}P.png", profile.player.min(4) + 1))
        }
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    fn draw_profile_at(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
        profile: &NameplateProfile,
        opacity: f32,
        now_ms: f64,
    ) {
        let has_title = !profile.title.is_empty();
        let has_dan = !profile.dan.is_empty();
        if self.legacy_sheet.is_none() {
            if let Some(base) = &self.base {
                self.blit_texture(frame, gs, base, x, y, opacity);
            }
            let counter = self.title_counter(now_ms);
            let (plate_x, plate_y) = (x + self.title_plate_offset.0, y + self.title_plate_offset.1);
            if has_title {
                self.draw_title_plate(frame, gs, x, y, profile, counter, opacity);
            } else if has_dan {
                if let Some(plate) = &self.dan_title {
                    self.blit_texture(frame, gs, plate, plate_x, plate_y, opacity);
                }
                let grade = profile.dan_grade.min(2) as usize;
                if let Some(gradation) =
                    self.extra(&format!("Title_Dan/{}.png", ["Clear", "FC", "AP"][grade]))
                {
                    self.blit_texture(frame, gs, &gradation, plate_x, plate_y, opacity);
                }
            }
            self.draw_rarity_stars(frame, gs, x, y, profile, counter, now_ms, opacity);
            self.draw_badges(frame, gs, x, y, profile, opacity);
            // A player with both a title and a dan gets the dan ring and its
            // clear gradation over the plate (Dan_Base.png + Dan_<Clear|FC|AP>.png).
            if has_title && has_dan {
                if let Some(dan_base) = &self.dan_base {
                    self.blit_texture(frame, gs, dan_base, x, y, opacity);
                }
                let grade = profile.dan_grade.min(2) as usize;
                if let Some(gradation) = &self.dan_gradation[grade] {
                    self.blit_texture(frame, gs, gradation, x, y, opacity);
                }
            }
            self.draw_title_effect(frame, gs, x, y, profile, now_ms, opacity);
            if let Some(player) = self.player_ring(profile) {
                self.blit_texture(frame, gs, &player, x, y, opacity);
            }
            if let Some(font) = font {
                self.draw_profile_titles(frame, gs, x, y, font, profile);
            }
            return;
        }
        if let Some(sheet) = &self.legacy_sheet {
            // CNamePlate.tNamePlateDraw, normal 1P TitleType/DanType zero.
            let cell_width = sheet.width;
            let cell_height = legacy_row_height(sheet);
            if cell_height == 0 {
                return;
            }
            let cell = |frame: &mut Frame, source_y| {
                sheet.blit(
                    frame,
                    0,
                    source_y,
                    cell_width,
                    cell_height,
                    x * gs,
                    y * gs,
                    cell_width as f32 * gs,
                    cell_height as f32 * gs,
                )
            };
            cell(frame, 3 * cell_height);
            // CNamePlate.cs:101-116 and 175-188: the title plate only with both a title and a dan.
            if let Some(title) = self.legacy_title.as_ref().filter(|_| has_title && has_dan) {
                title.blit(
                    frame,
                    0,
                    0,
                    title.width,
                    title.height,
                    (x - 2.0) * gs,
                    (y - 2.0) * gs,
                    title.width as f32 * gs,
                    title.height as f32 * gs,
                );
            }
            // CNamePlate.cs:118-122 and 190-194: the dan ring (row 7) and its clear grade (row 8 + DanType), for any dan.
            if has_dan {
                cell(frame, 7 * cell_height);
                cell(frame, (8 + profile.dan_grade.min(2) as usize) * cell_height);
            }
            // CNamePlate.cs:198-201: the 1P ring (row 0); row 2 for player 2; row 1 for the single-player right side.
            let ring_row = if profile.side == 1 {
                1
            } else if profile.player == 1 {
                2
            } else {
                0
            };
            cell(frame, ring_row * cell_height);
            if let Some(font) = font {
                self.draw_legacy_profile_titles(frame, gs, x, y, font, profile);
            }
            cell(frame, 4 * cell_height + 3);
        }
    }

    /// CNamePlate.tNamePlateDraw (0.5.3, the non-title draw) on the legacy sheet, at CNamePlate.cs:173-247's
    /// fixed centres: the dan at (69, 44) and at most 66 px wide; the title at (124, 22), 160 px wide, black;
    /// the name, white with a black edge, at (144, 44) with a dan and a title, (121, 44) with a title only,
    /// and (121, 36) alone, at most 120 px wide with a dan and 220 without. Point sizes: pfName 15 (12 with
    /// a title), pfTitle 11, pfdan 12.
    fn draw_legacy_profile_titles(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: &mut GlyphFont,
        profile: &NameplateProfile,
    ) {
        let has_title = !profile.title.is_empty();
        let has_dan = !profile.dan.is_empty();
        // CNamePlate.cs:217-251 draws the dan, its gold gradation, the title, then the name.
        if has_dan {
            // pfdan = DrawPrivateFont(dan, White, Black, 22) at 12 pt (CNamePlate.cs:74). The int edgePt overload
            // is DrawPrivateFont_E (CPrivateFastFont.cs:83-85): bottom-aligned like the name.
            draw_legacy_line(
                font,
                frame,
                gs,
                LegacyLine {
                    text: &profile.dan,
                    centre: (x + 69.0, y + 44.0),
                    points: 12,
                    edge: 10 * 12 / 22,
                    max_width: 66.0,
                    fill: 0xFFFF_FFFF,
                    outline: 0xFF00_0000,
                    bottom_line: true,
                    uniform: false,
                },
            );
            // NamePlateBase row 11, multiplied over the plate (CNamePlate.cs:221-226).
            if profile.dan_gold {
                if let Some(sheet) = &self.legacy_sheet {
                    let cell_height = legacy_row_height(sheet);
                    sheet.blit_with_opacity_tint_blend(
                        frame,
                        0,
                        11 * cell_height,
                        sheet.width,
                        cell_height,
                        x * gs,
                        y * gs,
                        sheet.width as f32 * gs,
                        cell_height as f32 * gs,
                        1.0,
                        None,
                        tja_render::BlendMode::Multi,
                    );
                }
            }
        }
        if has_title {
            // pfTitle = DrawPrivateFont(title, Black, Empty) at 11 pt: the edge pen is invisible but still pads.
            draw_legacy_line(
                font,
                frame,
                gs,
                LegacyLine {
                    text: &profile.title,
                    centre: (x + 124.0, y + 22.0),
                    points: 11,
                    edge: 10 * 11 / self.font_edge_ratio,
                    max_width: 160.0,
                    fill: 0xFF00_0000,
                    outline: 0,
                    bottom_line: false,
                    uniform: true,
                },
            );
        }
        let ((centre_x, centre_y), max_width, points) = legacy_name_layout(has_title, has_dan);
        draw_legacy_line(
            font,
            frame,
            gs,
            LegacyLine {
                text: &profile.name,
                centre: (x + centre_x, y + centre_y),
                points,
                edge: 10 * points / 25,
                max_width,
                fill: 0xFFFF_FFFF,
                outline: 0xFF00_0000,
                bottom_line: true,
                uniform: false,
            },
        );
    }

    fn draw_profile_titles(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: &mut GlyphFont,
        profile: &NameplateProfile,
    ) {
        let has_title = !profile.title.is_empty();
        let has_dan = !profile.dan.is_empty();
        // Script.lua uses the full font when a title exists, even without dan.
        let (name_offset, name_size, name_width) = match (has_title, has_dan) {
            (true, true) => (self.name_offset, self.name_font_size, self.text_widths[2]),
            (true, false) => (
                self.name_with_title.0,
                self.name_font_size,
                self.name_with_title.2,
            ),
            (false, true) => self.name_with_title,
            (false, false) => self.name_normal,
        };
        let upper = if has_title {
            profile.title.as_str()
        } else {
            profile.dan.as_str()
        };
        for (text, offset, points, fill, edged, max_width) in [
            (
                upper,
                self.title_offset,
                self.title_font_size,
                if has_title { 0xFF000000 } else { 0xFFFFFFFF },
                !has_title,
                if has_title {
                    self.text_widths[0]
                } else {
                    self.name_normal.2
                },
            ),
            (
                if has_title && has_dan {
                    profile.dan.as_str()
                } else {
                    ""
                },
                self.dan_offset,
                self.dan_font_size,
                0xFFFFFFFF,
                true,
                self.text_widths[1],
            ),
            (
                profile.name.as_str(),
                name_offset,
                name_size,
                0xFFFFFFFF,
                true,
                name_width,
            ),
        ] {
            let fill = self.text_colors.map_or(fill, |colors| colors.0);
            crate::fonts::draw_panel_text(
                font,
                frame,
                text,
                (x + offset.0, y + offset.1),
                (0.5, 0.5),
                points,
                max_width,
                (fill, self.text_colors.map_or(0xFF000000, |colors| colors.1)),
                if edged { self.text_outline_scale } else { 0.0 },
                gs,
            );
        }
    }

    pub(crate) fn position(&self) -> (f32, f32) {
        self.position
    }
}

#[cfg(test)]
mod tests;
