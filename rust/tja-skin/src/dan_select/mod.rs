//! Rendering for the layout-driven standard Dan stage in current OpenTaiko skins.
//!
//! A port of `Modules/Stages/dan_select`: Script.lua's board menu, standard_dan.lua's bar list and
//! confirm scroll, and standard_dan_contents_draw.lua's Contents panel. Positions, timings, draw
//! order and easing all come from `Config/layout.json` and `Config/animation.json`.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;
use tja_core::{DanExam, DanSong};
use tja_render::{font::GlyphFont, Frame, Texture};

use crate::dan_result::{color, modern_exam_name, DanPlate};
use crate::fonts::{draw_panel_text, open_taiko_text_size, wrap_lines};
use crate::select::{SongBar, SongBarKind};
use crate::texture;

const WHITE: u32 = 0xFFFF_FFFF;
const BLACK: u32 = 0xFF00_0000;
const CLEAR: u32 = 0;
/// `standard_dan_contents_draw.lua:71`: the exam range labels' load-time defaults (see `load`).
const MODULE_LOAD_MORE: &str = "or More";
const MODULE_LOAD_LESS: &str = "Less than";
/// Half the 25 px glyph-box bottom padding: `drawNumStr` centres its pre-baked digits on their ink.
const NUMBER_INK_NUDGE: f32 = 12.5;

mod draw;
use draw::Draw;

/// Which part of the stage is showing: the boards that choose a mode, or the standard dan list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DanStage {
    #[default]
    Menu,
    List,
}

/// The dan list's scroll slide: `elapsed_ms` since the cursor moved, `direction` -1 left / 1 right.
#[derive(Clone, Copy, Debug)]
pub struct DanScrollView {
    pub direction: i32,
    pub elapsed_ms: f64,
}

/// The confirm scroll: `choice` is the option drawn, `elapsed_ms` its open (or close) time.
#[derive(Clone, Copy, Debug)]
pub struct DanConfirmView {
    pub choice: usize,
    pub elapsed_ms: f64,
    pub closing: bool,
}

/// Everything time-driven the dan stage needs for one frame.
#[derive(Clone, Copy, Debug)]
pub struct DanStageAnim {
    pub stage: DanStage,
    pub menu_choice: usize,
    /// Each board's eased selection glow, in entry order.
    pub menu_hover: [f32; 3],
    /// Time into the boards' flight (the wait for the dojo doors already subtracted by the caller
    /// through `menu_delay_ms`).
    pub menu_elapsed_ms: f64,
    pub menu_delay_ms: f64,
    /// Board flight direction: false = flying in, true = flying out.
    pub menu_out: bool,
    /// Time since the dan list appeared; drives the bar stagger and every looping animation.
    pub list_elapsed_ms: f64,
    pub scroll: Option<DanScrollView>,
    /// `Shortcuts.speed()`: the effective song speed (`dan_play_speed`).
    pub speed: f32,
    /// The chosen dan's chart BPM (0 = unknown), for the speed notice's arrow beat.
    pub bpm: f32,
    /// `standard_dan.lua:752-755`: the speed note, `None` at 1x.
    pub speed_notice: Option<crate::dan_result::DanSpeedNotice>,
}

impl DanStageAnim {
    /// A settled list, for callers that only have the stage (compatibility probes).
    pub(crate) fn settled() -> Self {
        Self {
            stage: DanStage::List,
            menu_choice: 0,
            menu_hover: [1.0, 0.0, 0.0],
            menu_elapsed_ms: 10_000.0,
            menu_delay_ms: 0.0,
            menu_out: false,
            list_elapsed_ms: 10_000.0,
            scroll: None,
            speed: 1.0,
            bpm: 0.0,
            speed_notice: None,
        }
    }
}

/// The dan list's per-bar art: `DANTICK % 6` picks the SideBars frame, `DANTICKCOLOR` tints it.
#[derive(Clone, Copy, Debug, Default)]
pub struct DanBarMeta {
    pub tick: i32,
    /// `0x00RRGGBB` of `DANTICKCOLOR`; white leaves the art unchanged.
    pub tint: u32,
}

impl DanBarMeta {
    pub fn new(tick: i32, color: tja_core::DanTickColor) -> Self {
        Self {
            tick,
            tint: color.0 & 0x00FF_FFFF,
        }
    }
}

/// One frame's view of the dan list.
pub struct DanView<'a> {
    pub bars: &'a [SongBar],
    pub meta: &'a [DanBarMeta],
    pub cursor: usize,
    pub songs: &'a [DanSong],
    /// The dan songs of the entry the list is sliding away from (empty when not scrolling).
    pub prev_songs: &'a [DanSong],
    /// `GetDanBestPlay(selected node)`: the recorded exam bests the list prints.
    pub best: Option<&'a crate::dan_result::DanBest>,
}

pub(crate) struct DanSelectSkin {
    layout: Value,
    animation: Value,
    background: Texture,
    header: Texture,
    contents: Texture,
    side: [Option<Texture>; 6],
    side_back: Option<Texture>,
    side_folder: Option<Texture>,
    side_select: Option<Texture>,
    plate: Option<DanPlate>,
    row: Option<Texture>,
    number: Option<Texture>,
    difficulty: [Option<Texture>; 5],
    gauge: Option<Texture>,
    exam: [Option<Texture>; 2],
    exam_name: Option<Texture>,
    exam_range: Option<Texture>,
    exam_value: Option<Texture>,
    confirm: [Texture; 4],
    paper: Texture,
    roller: Texture,
    veil: Texture,
    hover: Texture,
    menu_card: [Option<Texture>; 2],
    menu_card_hover: Option<Texture>,
    menu_exit: Option<Texture>,
    menu_exit_hover: Option<Texture>,
    standard_title: String,
    standard_desc: String,
    pagoda_title: String,
    pagoda_desc: String,
    exit_title: String,
    question: String,
    exam_more: String,
    exam_less: String,
    /// `standard_dan.lua:752-755`: the speed note's texts (CreateGlyphCached + Locale).
    notice_no_grade: String,
    notice_not_recorded: String,
    song_speed_label: String,
    /// `Modules/Lib/Config/Shortcuts/layout.json`'s `speed` section.
    speed_layout: Value,
    /// `Layout.shortcuts.speed`: the notice's top-centre.
    speed_position: (f32, f32),
    speed_arrow: Option<Texture>,
    mod_icons: DanModIcons,
}

/// The dan stage's `ROActivities/modicons` row: eight slots in the menu layout.
struct DanModIcons {
    textures: HashMap<String, Texture>,
    offsets: [(f32, f32); 8],
    selected: [Option<String>; 8],
    values: [Option<String>; 2],
    value_color: u32,
    value_size: f32,
}

impl DanModIcons {
    fn load(skin: &Path) -> Self {
        let module = skin.join("Modules/ROActivities/modicons");
        let layout = texture::skin_json(&module.join("Config/layout.json")).unwrap_or(Value::Null);
        let menu = &layout["menu"];
        let x = list(
            menu,
            "offset_x",
            &[0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0],
        );
        let y = list(menu, "offset_y", &[0.0; 8]);
        let names = [
            "None",
            "Auto",
            "Flawless",
            "Timed",
            "TimedHard",
            "Doron",
            "Stealth",
            "Hidden",
            "Flashlight",
            "Just",
            "Safe",
            "Mirror",
            "Random",
            "Super",
            "Hyper",
        ];
        let mut textures = HashMap::new();
        for name in names {
            if let Ok(texture) =
                texture::from_file(&module.join("Textures/Mods").join(format!("{name}.png")))
            {
                textures.insert(name.to_owned(), texture);
            }
        }
        for (folder, count) in [("HS", 1), ("Timing", 5), ("SongSpeed", 2), ("Fun", 3)] {
            for index in 0..count {
                let relative = format!("Textures/Mods/{folder}/{index}.png");
                if let Ok(texture) = texture::from_file(&module.join(relative)) {
                    textures.insert(format!("{folder}/{index}"), texture);
                }
            }
        }
        Self {
            textures,
            offsets: std::array::from_fn(|i| {
                (
                    x.get(i).copied().unwrap_or(i as f32 * 45.0),
                    y.get(i).copied().unwrap_or(0.0),
                )
            }),
            selected: std::array::from_fn(|_| None),
            values: [None, None],
            value_color: color(&layout["value"]["color"], WHITE),
            value_size: number(&layout["value"], "font_size"),
        }
    }

    /// CONFIG's live mods: scroll, doron/stealth, mirror/random, fun, just/safe, timing, song speed,
    /// and Auto in the last slot (`GetAutoStatus`).
    fn configure(&mut self, options: &crate::play_options::PlayOptions) {
        let v = options.values;
        self.selected = std::array::from_fn(|_| None);
        self.values = [None, None];
        // Pocket's scroll speed index: 1 = x1.0; anything else shows the single HS icon.
        if v[0] != 1 {
            self.selected[0] = Some("HS/0".into());
            self.values[0] = Some(scroll_speed_label(v[0]));
        }
        self.selected[1] = match v[1] {
            1 => Some("Doron".into()),
            2 => Some("Stealth".into()),
            _ => None,
        };
        self.selected[2] = match (v[2], v[3]) {
            (1, 0) => Some("Mirror".into()),
            (_, 1) => Some("Random".into()),
            (0, 2) => Some("Super".into()),
            (1, 2) => Some("Hyper".into()),
            _ => None,
        };
        if v[11] > 0 {
            self.selected[3] = Some(format!("Fun/{}", v[11].clamp(1, 3)));
        }
        self.selected[4] = match v[5] {
            1 => Some("Just".into()),
            2 => Some("Safe".into()),
            _ => None,
        };
        if v[4] != 2 {
            self.selected[5] = Some(format!("Timing/{}", v[4].clamp(0, 4)));
        }
        if v[9] != 5 {
            self.selected[6] = Some(format!("SongSpeed/{}", usize::from(v[9] > 5)));
            self.values[1] = Some(format!("{:.2}", v[9] as f64 / 20.0));
        }
        if v[8] != 0 {
            self.selected[7] = Some("Auto".into());
        }
    }

    fn draw(&self, draw: &mut Draw<'_, '_>, position: (f32, f32)) {
        for (index, selected) in self.selected.iter().enumerate() {
            let Some(texture) = selected.as_deref().and_then(|name| self.textures.get(name)) else {
                continue;
            };
            let (dx, dy) = self.offsets[index];
            let at = add(position, (dx, dy));
            draw.tex(Some(texture), at, WHITE, 1.0);
            let value = match index {
                0 => self.values[0].as_deref(),
                6 => self.values[1].as_deref(),
                _ => None,
            };
            let Some(value) = value else { continue };
            let y = at.1 + texture.height as f32 - self.value_size / 2.0;
            draw.text(
                value,
                (at.0 + texture.width as f32 / 2.0, y),
                self.value_size,
                texture.width as f32 + 50.0,
                (0.5, 0.5),
                self.value_color,
                CLEAR,
            );
        }
    }
}

fn scroll_speed_label(index: i32) -> String {
    crate::play_options::SPEEDS
        .get(index.clamp(0, 15) as usize)
        .copied()
        .unwrap_or("1.0")
        .to_owned()
}

/// `standard_dan.lua` / `Script.lua` defaults, shared with `select.rs`'s
/// fallbacks when no dan skin is loaded (one source for both).
pub(crate) const DEFAULT_LIST_CONTENT_SLIDE_S: f64 = 0.25;
pub(crate) const DEFAULT_CONFIRM_OPEN_S: f64 = 0.45;
pub(crate) const DEFAULT_CONFIRM_CLOSE_S: f64 = 0.22;
pub(crate) const DEFAULT_MENU_SLIDE_IN_S: f64 = 0.55;
pub(crate) const DEFAULT_MENU_CARD_STAGGER_S: f64 = 0.09;
pub(crate) const DEFAULT_MENU_SLIDE_OUT_S: f64 = 0.38;
pub(crate) const DEFAULT_MENU_OUT_HOLD_S: f64 = 0.1;
pub(crate) const DEFAULT_BAR_STAGGER_S: f64 = 0.05;
pub(crate) const DEFAULT_VISIBLE_BEFORE: f32 = 7.0;
pub(crate) const DEFAULT_VISIBLE_AFTER: f32 = 8.0;
pub(crate) const DEFAULT_LIST_SLIDE_MS: f64 = DEFAULT_LIST_CONTENT_SLIDE_S * 1000.0;
pub(crate) const DEFAULT_CONFIRM_OPEN_MS: f64 = DEFAULT_CONFIRM_OPEN_S * 1000.0;
pub(crate) const DEFAULT_CONFIRM_CLOSE_MS: f64 = DEFAULT_CONFIRM_CLOSE_S * 1000.0;
pub(crate) const DEFAULT_MENU_LANDED_MS: f64 =
    (DEFAULT_MENU_SLIDE_IN_S + DEFAULT_MENU_CARD_STAGGER_S) * 1000.0;
pub(crate) const DEFAULT_MENU_OUT_DONE_MS: f64 =
    (DEFAULT_MENU_SLIDE_OUT_S + DEFAULT_MENU_CARD_STAGGER_S + DEFAULT_MENU_OUT_HOLD_S) * 1000.0;
pub(crate) const DEFAULT_BAR_STAGGER_MS: f64 = DEFAULT_BAR_STAGGER_S * 1000.0;
pub(crate) const DEFAULT_LIST_SETUP_MS: f64 =
    (DEFAULT_VISIBLE_BEFORE as f64 + DEFAULT_VISIBLE_AFTER as f64) * DEFAULT_BAR_STAGGER_S * 1000.0;
pub(crate) const DEFAULT_BAR_RANGE: (isize, isize) = (
    DEFAULT_VISIBLE_BEFORE as isize,
    DEFAULT_VISIBLE_AFTER as isize,
);

impl DanSelectSkin {
    pub(crate) fn has_board_menu(&self) -> bool {
        self.menu_card[0].is_some() && self.menu_card[1].is_some() && self.menu_exit.is_some()
    }

    pub(crate) fn load(skin: &Path) -> Option<Self> {
        let stage = skin.join("Modules/Stages/dan_select");
        let layout = texture::skin_json(&stage.join("Config/layout.json"))?;
        let animation = texture::skin_json(&stage.join("Config/animation.json"))?;
        let confirm = &layout["confirm"];
        for key in ["button_w", "button_h", "button_scale"] {
            if number(confirm, key) <= 0.0 {
                return None;
            }
        }
        let tex = |name: &str| {
            texture::from_file(&stage.join("Textures").join(format!("{name}.png"))).ok()
        };
        let strings = texture::skin_strings(skin, "dan_select.json");
        let string =
            |key: &str, fallback: &str| texture::skin_string(&strings, key, fallback).to_owned();
        Some(Self {
            background: tex("Background")?,
            header: tex("Header")?,
            contents: tex("Contents")?,
            side: std::array::from_fn(|i| tex(&format!("SideBars/{i}"))),
            side_back: tex("SideBars/Back"),
            side_folder: tex("SideBars/Folder"),
            side_select: tex("SideBars/Select"),
            plate: DanPlate::load(skin),
            row: tex("Contents/DanSong"),
            number: tex("Contents/DanSongNb"),
            difficulty: std::array::from_fn(|i| tex(&format!("Contents/DanSongDiff_{i}"))),
            gauge: tex("Contents/Gauge"),
            exam: [tex("Contents/DanExam"), tex("Contents/DanExamLong")],
            exam_name: tex("Contents/ExamName"),
            exam_range: tex("Contents/ExamRange"),
            exam_value: tex("Contents/ExamValue"),
            confirm: [
                tex("Confirm/0")?,
                tex("Confirm/1")?,
                tex("Confirm/2")?,
                tex("Confirm/3")?,
            ],
            paper: tex("Confirm/scroll_paper")?,
            roller: tex("Confirm/scroll_roller")?,
            veil: tex("Confirm/BgTile")?,
            hover: tex("Confirm/Hover")?,
            menu_card: [tex("Menu/card_standard"), tex("Menu/card_pagoda")],
            menu_card_hover: tex("Menu/card_hover"),
            menu_exit: tex("Menu/exit"),
            menu_exit_hover: tex("Menu/exit_hover"),
            standard_title: string("DANSELECT_STANDARD", "Standard Dan Challenge"),
            standard_desc: string(
                "DANSELECT_STANDARD_DESC",
                "Prove your skills through the dojo's selection!",
            ),
            pagoda_title: string("PAGODA_TITLE", "Pagoda of the Unknown"),
            pagoda_desc: string(
                "DANSELECT_PAGODA_DESC",
                "Go through multiple randomized dans in a row!",
            ),
            exit_title: string("DANSELECT_EXIT", "Exit"),
            question: string("DANSELECT_CONFIRM", "Take the challenge?"),
            // `standard_dan_contents_draw.lua` caches these two in `M.load()` (line 221), which the
            // stage's `onStart` runs (Script.lua:263 → standard_dan.lua:394, 282). On the PC every
            // module's onStart runs from `CStageStartup.cs:80` (`CSkin.LoadModulesIncrementally`),
            // *before* `TextureLoader.cs:704` creates `Databases.SkinLocaleManager`; `LuaTheme.cs:78-80`
            // therefore has no manager and answers `[LOCALE NOT FOUND: key]`, which `tr()` (line 74)
            // rejects, so the module's own literals from line 71 stay. The confirm title is looked up
            // at draw time (standard_dan.lua:812) and does see the manager, which is why the reference
            // shows it in Japanese. Resolving these two through the locale would be a different rule.
            exam_more: MODULE_LOAD_MORE.into(),
            exam_less: MODULE_LOAD_LESS.into(),
            notice_no_grade: string("DANSELECT_NO_GRADE", "Not recorded, no dan grade"),
            notice_not_recorded: string("DANSELECT_NOT_RECORDED", "Not recorded"),
            song_speed_label: string("SONGSELECT_SONG_SPEED", "Song speed"),
            speed_layout: texture::skin_json(
                &skin.join("Modules/Lib/Config/Shortcuts/layout.json"),
            )
            .map(|layout| layout["speed"].clone())
            .unwrap_or(Value::Null),
            speed_position: {
                let speed = list(&layout["shortcuts"], "speed", &[165.0, 84.0]);
                (
                    speed.first().copied().unwrap_or(165.0),
                    speed.get(1).copied().unwrap_or(84.0),
                )
            },
            speed_arrow: texture::from_file(&skin.join("Modules/Lib/Shortcuts/speed_arrow.png"))
                .ok(),
            mod_icons: DanModIcons::load(skin),
            layout,
            animation,
        })
    }

    pub(crate) fn player_position(&self) -> (f32, f32) {
        point(&self.layout["player"])
    }

    /// `standard_dan.lua` M._setup_entry's CONFIG mods feed the icons.
    pub(crate) fn configure_play_options(&mut self, options: &crate::play_options::PlayOptions) {
        self.mod_icons.configure(options);
    }

    /// `List.content_slide_s`, the longest dan-list scroll animation.
    pub(crate) fn list_slide_ms(&self) -> f64 {
        number_f64(
            &self.animation["list"],
            "content_slide_s",
            DEFAULT_LIST_CONTENT_SLIDE_S,
        ) * 1000.0
    }

    pub(crate) fn confirm_open_ms(&self) -> f64 {
        number_f64(&self.animation["confirm"], "open_s", DEFAULT_CONFIRM_OPEN_S) * 1000.0
    }

    pub(crate) fn confirm_close_ms(&self) -> f64 {
        number_f64(
            &self.animation["confirm"],
            "close_s",
            DEFAULT_CONFIRM_CLOSE_S,
        ) * 1000.0
    }

    /// Script.lua `flight()` reports `landed` at `slide_in_s + card_stagger_s`: the boards take
    /// their choice only from then on.
    pub(crate) fn menu_landed_ms(&self) -> f64 {
        let menu = &self.animation["menu"];
        (number_f64(menu, "slide_in_s", DEFAULT_MENU_SLIDE_IN_S)
            + number_f64(menu, "card_stagger_s", DEFAULT_MENU_CARD_STAGGER_S))
            * 1000.0
    }

    /// `standard_dan.lua`'s `song_select_setup` ends once the last of the 16 bar slots has appeared
    /// (`(PAGE_SIZE - 1) * bar_stagger_s`); input is ignored until then.
    pub(crate) fn list_setup_ms(&self) -> f64 {
        let bars = &self.layout["bars"];
        let before = number_s(bars, "visible_before", DEFAULT_VISIBLE_BEFORE);
        let after = number_s(bars, "visible_after", DEFAULT_VISIBLE_AFTER);
        let stagger = number_f64(
            &self.animation["list"],
            "bar_stagger_s",
            DEFAULT_BAR_STAGGER_S,
        );
        ((before + after).max(0.0) as f64) * stagger * 1000.0
    }

    /// `List.bar_stagger_s`: the gap between two bar slots appearing.
    pub(crate) fn bar_stagger_ms(&self) -> f64 {
        number_f64(
            &self.animation["list"],
            "bar_stagger_s",
            DEFAULT_BAR_STAGGER_S,
        ) * 1000.0
    }

    /// `bars.visible_before` / `visible_after`: the slot offsets around the choice.
    pub(crate) fn bar_range(&self) -> (isize, isize) {
        let bars = &self.layout["bars"];
        (
            (number_s(bars, "visible_before", DEFAULT_VISIBLE_BEFORE) as isize).clamp(0, 64),
            (number_s(bars, "visible_after", DEFAULT_VISIBLE_AFTER) as isize).clamp(0, 64),
        )
    }

    /// Script.lua `flight()` for the boards, once their `menu_out_done_ms` is reached.
    pub(crate) fn menu_out_done_ms(&self) -> f64 {
        let menu = &self.animation["menu"];
        (number_f64(menu, "slide_out_s", DEFAULT_MENU_SLIDE_OUT_S)
            + number_f64(menu, "card_stagger_s", DEFAULT_MENU_CARD_STAGGER_S)
            + number_f64(menu, "out_hold_s", DEFAULT_MENU_OUT_HOLD_S))
            * 1000.0
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        scale: f32,
        resolution: (f32, f32),
        view: DanView<'_>,
        anim: DanStageAnim,
        font: Option<&mut GlyphFont>,
    ) {
        let mut draw = Draw { frame, scale, font };
        draw.center(&self.background, (resolution.0 / 2.0, resolution.1 / 2.0));
        if anim.stage == DanStage::Menu {
            self.draw_menu(&mut draw, resolution, anim);
            return;
        }
        let Some(selected) = view.bars.get(view.cursor) else {
            draw.text_string(
                &texture::localized_text("段位譜面がありません"),
                (resolution.0 / 2.0, resolution.1 / 2.0),
                34.0,
                resolution.0 * 0.75,
                (0.5, 0.5),
                WHITE,
                BLACK,
            );
            return;
        };

        // Content panels: the entry being left slides out, the chosen one slides in.
        let (slide, prev_slide) = self.content_offsets(anim);
        if let Some(prev) = prev_slide {
            if !view.prev_songs.is_empty() {
                let content = add(point(&self.layout["content"]), (0.0, prev));
                draw.tex(Some(&self.contents), content, WHITE, 1.0);
                self.draw_contents(&mut draw, content, view.prev_songs, anim.list_elapsed_ms);
            }
        }
        if selected.kind == SongBarKind::Song {
            let content = add(point(&self.layout["content"]), (0.0, slide));
            draw.tex(Some(&self.contents), content, WHITE, 1.0);
            self.draw_contents(&mut draw, content, view.songs, anim.list_elapsed_ms);
            self.draw_exams(
                &mut draw,
                content,
                view.songs,
                view.best,
                anim.list_elapsed_ms,
            );
            if let Some(plate) = &self.plate {
                let meta = view.meta.get(view.cursor).copied().unwrap_or_default();
                plate.draw_styled(
                    draw.frame,
                    scale,
                    point(&self.layout["danplate"]),
                    &selected.title,
                    draw.font.as_deref_mut(),
                    meta.tick,
                    tja_core::DanTickColor(meta.tint),
                    false,
                    0.0,
                    1.0,
                );
            }
        }

        // Header art and the chosen entry's lines.
        let header = &self.layout["header"];
        let fonts = &self.layout["fonts"];
        let header_width = number(header, "title_max_width");
        draw.tex(Some(&self.header), point(header), WHITE, 1.0);
        let title = if selected.kind == SongBarKind::BackBox {
            "Back"
        } else {
            &selected.title
        };
        draw.text_string(
            title,
            (number(header, "title_x"), number(header, "title_y")),
            number(fonts, "header_title"),
            header_width,
            (0.5, 0.5),
            WHITE,
            BLACK,
        );
        if selected.kind == SongBarKind::Song && !selected.subtitle.is_empty() {
            draw.text_string(
                &selected.subtitle,
                (number(header, "title_x"), number(header, "sub_y")),
                number(fonts, "header_sub"),
                header_width,
                (0.5, 0.5),
                WHITE,
                BLACK,
            );
        }

        self.draw_bars(&mut draw, &view, anim);
        let player = point(&self.layout["player"]);
        self.mod_icons.draw(
            &mut draw,
            add(player, (0.0, number(&self.layout["player"], "modicons_dy"))),
        );
        // standard_dan.lua:750-755: the shortcuts line's speed notice, after the mod icons.
        self.draw_speed_notice(&mut draw, anim);
    }

    /// `Shortcuts:drawSpeed` (`standard_dan.lua:752-755`): the effective song speed, its two
    /// pulsing arrows and the "not recorded" note, centred at `Layout.shortcuts.speed`.
    fn draw_speed_notice(&self, draw: &mut Draw<'_, '_>, anim: DanStageAnim) {
        let Some(notice) = anim.speed_notice else {
            return;
        };
        let mult = anim.speed;
        if mult == 1.0 || !mult.is_finite() {
            return;
        }
        let cfg = &self.speed_layout;
        let slow = speed_color(cfg["slow_color"].as_str(), 0xFF95CCFF);
        let fast = speed_color(cfg["fast_color"].as_str(), 0xFFFF9EC3);
        let col = if mult < 1.0 { slow } else { fast };
        let (x, y) = self.speed_position;
        let value_dy = number_s(cfg, "value_dy", 24.0);
        let note_dy = number_s(cfg, "note_dy", 34.0);
        let arrow_gap = number_s(cfg, "arrow_gap", 40.0);
        let arrow_min = number_s(cfg, "arrow_opacity_min", 0.25);
        let label_font = number_s(cfg, "label_font", 18.0);
        let value_font = number_s(cfg, "value_font", 28.0);
        let beat = if anim.bpm > 0.0 {
            (60_000.0 / (anim.bpm * mult)).clamp(
                number_s(cfg, "beat_min_ms", 150.0).max(1.0),
                number_s(cfg, "beat_max_ms", 2000.0).max(1.0),
            )
        } else {
            number_s(cfg, "beat_default_ms", 600.0).max(1.0)
        };
        let vy = y + value_dy;
        let elapsed = anim.list_elapsed_ms.max(0.0) as f32;
        let mut phase = (elapsed % beat) / beat;
        if mult < 1.0 {
            phase = 1.0 - phase;
        }
        let line = draw.font.as_deref().map_or(0.0, |font| {
            font.line_height(open_taiko_text_size(value_font) * draw.scale) / draw.scale
        });
        if let Some(arrow) = &self.speed_arrow {
            for i in 0..2 {
                let p = (phase - i as f32 * 0.5).rem_euclid(1.0);
                let opacity = arrow_min
                    + (1.0 - arrow_min) * (0.5 + 0.5 * (2.0 * std::f32::consts::PI * p).cos());
                draw.tex(
                    Some(arrow),
                    (
                        x + (i as f32 - 0.5) * arrow_gap - arrow.width as f32 / 2.0,
                        vy + line / 2.0 - arrow.height as f32 / 2.0,
                    ),
                    col,
                    opacity.clamp(0.0, 1.0),
                );
            }
        }
        draw.text(
            &self.song_speed_label,
            (x, y),
            label_font,
            4000.0,
            (0.5, 0.0),
            col,
            CLEAR,
        );
        draw.text(
            &format!("x{mult:.2}"),
            (x, vy),
            value_font,
            4000.0,
            (0.5, 0.0),
            col,
            CLEAR,
        );
        let note = match notice {
            crate::dan_result::DanSpeedNotice::NotRecordedNoGrade => &self.notice_no_grade,
            crate::dan_result::DanSpeedNotice::NotRecorded => &self.notice_not_recorded,
        };
        draw.text(
            note,
            (x, vy + note_dy),
            label_font,
            4000.0,
            (0.5, 0.0),
            col,
            CLEAR,
        );
    }

    fn draw_bars(&self, draw: &mut Draw<'_, '_>, view: &DanView<'_>, anim: DanStageAnim) {
        let bars = &self.layout["bars"];
        let fonts = &self.layout["fonts"];
        let before = (number(bars, "visible_before") as isize).clamp(0, 64);
        let after = (number(bars, "visible_after") as isize).clamp(0, 64);
        let stagger = number_s(&self.animation["list"], "bar_stagger_s", 0.05) as f64 * 1000.0;
        let (bar_sel_x, bar_y_offset) = self.bar_offsets(anim);
        let pulse = &self.animation["list"]["select_pulse"];
        let pulse = select_pulse(
            anim.list_elapsed_ms,
            number(pulse, "from"),
            number(pulse, "to"),
            number_f64(pulse, "dur_s", 0.6) * 1000.0,
        );
        for offset in -before..=after {
            let Some(index) = view.cursor.checked_add_signed(offset) else {
                continue;
            };
            let Some(bar) = view.bars.get(index) else {
                continue;
            };
            // Each bar appears `bar_stagger_s` after the one before it.
            if anim.list_elapsed_ms < (offset + before) as f64 * stagger {
                continue;
            }
            let is_sel = offset == 0;
            let x = if is_sel {
                bar_sel_x
            } else {
                number(bars, "other_x")
            };
            let y = number(bars, "sel_y") + offset as f32 * number(bars, "gap_y") + bar_y_offset;
            let meta = view.meta.get(index).copied().unwrap_or_default();
            let texture = match bar.kind {
                SongBarKind::Song => self.side[meta.tick.rem_euclid(6) as usize].as_ref(),
                SongBarKind::Box => self.side_folder.as_ref(),
                SongBarKind::BackBox => self.side_back.as_ref(),
                SongBarKind::Random => None,
            };
            draw.tex(texture, (x, y), meta.tint, 1.0);
            if is_sel {
                draw.tex(self.side_select.as_ref(), (x, y), WHITE, pulse);
            }
            if bar.kind == SongBarKind::Song {
                let title_x = number(
                    bars,
                    if is_sel {
                        "title_sel_x"
                    } else {
                        "title_other_x"
                    },
                );
                let bar_x = number(bars, if is_sel { "sel_x" } else { "other_x" });
                draw.text_string(
                    &bar.title,
                    (
                        x + title_x - bar_x,
                        y + number(bars, "title_y") - number(bars, "sel_y"),
                    ),
                    number(fonts, "bar_title"),
                    number(bars, "title_max_width"),
                    (0.5, 0.5),
                    WHITE,
                    BLACK,
                );
            }
        }
    }

    /// `standard_dan.lua` M.update: the content slide and the bars' own slide.
    fn content_offsets(&self, anim: DanStageAnim) -> (f32, Option<f32>) {
        let Some(scroll) = anim.scroll else {
            return (0.0, None);
        };
        let list = &self.animation["list"];
        let duration = number_s(list, "content_slide_s", 0.25) * 1000.0;
        let k = ease_out_quad(scroll.elapsed_ms as f32 / duration.max(1.0));
        let from = -(scroll.direction as f32) * number(list, "content_slide_px");
        let current = from * (1.0 - k);
        let previous = current - from;
        (current, Some(previous))
    }

    fn bar_offsets(&self, anim: DanStageAnim) -> (f32, f32) {
        let bars = &self.layout["bars"];
        let sel_x = number(bars, "sel_x");
        let Some(scroll) = anim.scroll else {
            return (sel_x, 0.0);
        };
        let list = &self.animation["list"];
        let duration = number_s(list, "bar_slide_s", 0.15) * 1000.0;
        let k = ease(
            list["ease_mode"].as_str().unwrap_or("OUT"),
            list["ease_curve"].as_str().unwrap_or("QUAD"),
            scroll.elapsed_ms / duration.max(1.0) as f64,
        );
        (
            lerp(number(bars, "other_x"), sel_x, k),
            scroll.direction as f32 * number(bars, "gap_y") * (1.0 - k),
        )
    }

    /// `standard_dan_contents_draw.lua`: the song bars, clipped to 33..334 of Contents.png.
    fn draw_contents(
        &self,
        draw: &mut Draw<'_, '_>,
        origin: (f32, f32),
        songs: &[DanSong],
        elapsed_ms: f64,
    ) {
        let Some(row_texture) = &self.row else { return };
        let data = &self.layout["contents"];
        let rows = &data["songs"];
        let bar = &data["song_bar"];
        let fonts = &data["fonts"];
        let clip_top = number(data, "clip_top");
        let clip_bottom = number(data, "clip_bottom");
        let gap = number(rows, "gap_y");
        let scroll_from = number(rows, "scroll_from");
        let bar_x = number(rows, "x");
        let first_y = number(rows, "first_y");
        let count = songs.len();
        if count == 0 {
            return;
        }
        let scrolling = (count as f32) >= scroll_from;
        let total_h = count as f32 * gap;
        let scroll_y = if scrolling {
            (elapsed_ms as f32 / 1000.0
                * number_s(&self.animation["contents"], "scroll_px_per_s", 35.0))
            .rem_euclid(total_h)
        } else {
            0.0
        };
        let bar_h = row_texture.height as f32;
        let width = self.contents.width as f32;
        let clip = (
            origin.0 * draw.scale,
            (origin.1 + clip_top) * draw.scale,
            width * draw.scale,
            (clip_bottom - clip_top) * draw.scale,
        );
        draw.frame
            .with_clip(clip.0, clip.1, clip.2, clip.3, |frame| {
                let mut inner = Draw {
                    frame,
                    scale: draw.scale,
                    font: draw.font.as_deref_mut(),
                };
                let place = |inner: &mut Draw<'_, '_>, song: usize, rel_y: f32| {
                    if rel_y >= clip_bottom || rel_y + bar_h <= clip_top {
                        return;
                    }
                    self.draw_bar(
                        inner,
                        origin,
                        bar_x,
                        rel_y,
                        song,
                        &songs[song],
                        row_texture,
                        bar,
                        fonts,
                    );
                };
                for index in 0..count {
                    let virtual_y = first_y + index as f32 * gap;
                    if !scrolling {
                        place(&mut inner, index, virtual_y);
                        continue;
                    }
                    let rel_y = (virtual_y - scroll_y).rem_euclid(total_h);
                    place(&mut inner, index, rel_y);
                    place(&mut inner, index, rel_y - total_h);
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_bar(
        &self,
        draw: &mut Draw<'_, '_>,
        origin: (f32, f32),
        bar_x: f32,
        rel_y: f32,
        index: usize,
        song: &DanSong,
        row_texture: &Texture,
        bar: &Value,
        fonts: &Value,
    ) {
        let data = &self.layout["contents"];
        let p = add(origin, (bar_x, rel_y));
        draw.tex(Some(row_texture), p, WHITE, 1.0);
        let (tint, shade) = ordinal_colors(&data["stamp_colors"], index);
        draw.tex(self.number.as_ref(), add(p, point(&bar["nb"])), tint, 1.0);
        let diff = song.difficulty.clamp(0, 4) as usize;
        draw.tex(
            self.difficulty[diff].as_ref(),
            add(p, point(&bar["diff"])),
            WHITE,
            1.0,
        );
        let outline = color(&data["diff_outline_colors"]["list"][diff], BLACK);
        draw.text_string(
            &ordinal(index + 1),
            add(p, point(&bar["nb_text"])),
            number(fonts, "ordinal"),
            number(&bar["nb_text"], "max_width"),
            (0.5, 0.5),
            WHITE,
            shade,
        );
        // A plus level's "+" overlaps the last digit's top-right corner.
        let level = song.level.to_string();
        let plus = song.level_is_plus();
        let level_x = number(&bar["level"], "x")
            + if plus {
                number(&bar["level"], "plus_shift")
            } else {
                0.0
            };
        draw.text_string(
            &level,
            add(p, (level_x, number(&bar["level"], "y"))),
            number(fonts, "level"),
            number(&bar["level"], "max_width"),
            (0.5, 0.5),
            WHITE,
            outline,
        );
        if plus {
            let ink = draw.font.as_deref().map_or(0.0, |font| {
                font.measure_text(
                    &level,
                    open_taiko_text_size(number(fonts, "level")) * draw.scale,
                ) / draw.scale
            });
            let right = level_x + (ink / 2.0).floor();
            draw.text_string(
                "+",
                add(
                    p,
                    (
                        right + number(&bar["level"], "plus_dx"),
                        number(&bar["level"], "y") + number(&bar["level"], "plus_dy"),
                    ),
                ),
                number(fonts, "level_plus"),
                number(&bar["level"], "max_width"),
                (0.5, 0.5),
                WHITE,
                outline,
            );
        }
        // 0.7.0.7 hides hidden-dan titles only on the result screen (CStageResult.cs:176), not here.
        let title = &song.title;
        draw.text_string(
            title,
            add(p, point(&bar["title"])),
            number(fonts, "title"),
            number(&bar["title"], "max_width"),
            (0.0, 0.5),
            BLACK,
            CLEAR,
        );
        if !song.genre.is_empty() {
            draw.text_string(
                &song.genre,
                add(p, point(&bar["sub"])),
                number(fonts, "sub"),
                number(&bar["sub"], "max_width"),
                (0.0, 0.5),
                BLACK,
                CLEAR,
            );
        }
    }

    /// `standard_dan_contents_draw.lua` drawExams: the gauge and the two-column exam grid.
    fn draw_exams(
        &self,
        draw: &mut Draw<'_, '_>,
        origin: (f32, f32),
        songs: &[DanSong],
        best: Option<&crate::dan_result::DanBest>,
        elapsed_ms: f64,
    ) {
        if songs.is_empty() {
            return;
        }
        let data = &self.layout["contents"];
        let gauge = &data["gauge"];
        if let (Some(texture), Some(exam)) = (&self.gauge, exam_of(songs, 1)) {
            let position = add(origin, point(gauge));
            draw.tex(Some(texture), position, color(&gauge["color"], WHITE), 1.0);
            let width = texture.width * exam.red_value.clamp(0, 100) as usize / 100;
            if width > 0 {
                texture.blit_tinted(
                    draw.frame,
                    0,
                    0,
                    width,
                    texture.height,
                    position.0 * draw.scale,
                    position.1 * draw.scale,
                    width as f32 * draw.scale,
                    texture.height as f32 * draw.scale,
                    color(&gauge["fill_color"], WHITE),
                );
            }
        }
        let grid = &data["exam_grid"];
        let bar_w = self.exam[0]
            .as_ref()
            .map_or(number(grid, "bar_w_fallback"), |texture| {
                texture.width as f32
            });
        let bar_h = self.exam[0]
            .as_ref()
            .map_or(number(grid, "bar_h_fallback"), |texture| {
                texture.height as f32
            });
        let long_w = self.exam[1]
            .as_ref()
            .map_or(bar_w * 2.0 + number(grid, "gap"), |texture| {
                texture.width as f32
            });
        let gap = number(grid, "gap");
        for row in 0..3 {
            let left = exam_of(songs, 2 + row);
            let right = exam_of(songs, 5 + row);
            let position = add(
                origin,
                (
                    number(grid, "x"),
                    number(grid, "y") + row as f32 * (bar_h + gap),
                ),
            );
            match (left, right) {
                (Some(left), Some(right)) => {
                    let right_position = add(position, (bar_w + gap, 0.0));
                    draw.tex(self.exam[0].as_ref(), position, WHITE, 1.0);
                    draw.tex(self.exam[0].as_ref(), right_position, WHITE, 1.0);
                    self.draw_exam_bar(draw, position, bar_w, songs, best, left, false, elapsed_ms);
                    self.draw_exam_bar(
                        draw,
                        right_position,
                        bar_w,
                        songs,
                        best,
                        right,
                        false,
                        elapsed_ms,
                    );
                }
                (Some(exam), None) | (None, Some(exam)) => {
                    draw.tex(self.exam[1].as_ref(), position, WHITE, 1.0);
                    self.draw_exam_bar(draw, position, long_w, songs, best, exam, true, elapsed_ms);
                }
                (None, None) => {}
            }
        }
    }

    /// One `DanExam` bar's overlays, its name and range, and its value column.
    #[allow(clippy::too_many_arguments)]
    fn draw_exam_bar(
        &self,
        draw: &mut Draw<'_, '_>,
        position: (f32, f32),
        bar_w: f32,
        songs: &[DanSong],
        best: Option<&crate::dan_result::DanBest>,
        exam: &DanExam,
        long: bool,
        elapsed_ms: f64,
    ) {
        let data = &self.layout["contents"];
        let bar = &data["exam_bar"];
        let fonts = &data["fonts"];
        let range_color = color(
            &bar[if exam.less {
                "range_less_color"
            } else {
                "range_more_color"
            }],
            BLACK,
        );
        draw.tex(
            self.exam_name.as_ref(),
            add(position, point(&bar["name"])),
            WHITE,
            1.0,
        );
        draw.tex(
            self.exam_range.as_ref(),
            add(position, point(&bar["range"])),
            range_color,
            1.0,
        );
        draw.text_string(
            &modern_exam_name(exam.kind),
            add(position, point(&bar["name_text"])),
            number(fonts, "exam_name"),
            number(bar, "text_max_width"),
            (0.5, 0.5),
            WHITE,
            color(&bar["name_outline_color"], BLACK),
        );
        let range = if exam.less {
            &self.exam_less
        } else {
            &self.exam_more
        };
        draw.text_string(
            range,
            add(position, point(&bar["range_text"])),
            number(fonts, "exam_range"),
            number(bar, "text_max_width"),
            (0.5, 0.5),
            WHITE,
            range_color,
        );
        // `getSlotInfo`: song 2's exam being set means the exam is per song.
        let individual = songs.iter().skip(1).any(|song| {
            song.exams
                .iter()
                .any(|candidate| candidate.slot == exam.slot)
        });
        if individual {
            self.draw_exam_values(
                draw, position, bar_w, songs, best, exam.slot, long, elapsed_ms,
            );
        } else {
            // `drawNumStr`: the pre-baked number glyphs are centred on their ink, not on the
            // 25 px glyph box the panel fonts carry.
            draw.text_number(
                &exam.red_value.to_string(),
                add(
                    add(position, point(&bar["global_value"])),
                    (0.0, NUMBER_INK_NUDGE),
                ),
                number(fonts, "number_big"),
                400.0,
                (0.0, 0.5),
                BLACK,
                CLEAR,
            );
            // standard_dan_contents_draw.lua:569-572: `best_scores[0]`, "--" without a record.
            let best_value = best_amount(best, exam.slot)
                .map_or_else(|| "--".to_owned(), |amount| amount.to_string());
            draw.text_number(
                &best_value,
                add(
                    add(position, point(&bar["global_best"])),
                    (0.0, NUMBER_INK_NUDGE),
                ),
                number(fonts, "number_small"),
                400.0,
                (0.0, 0.5),
                BLACK,
                CLEAR,
            );
        }
    }

    /// The individual exam's per-song `ExamValue` blocks, scrolling and clipped to the bar.
    #[allow(clippy::too_many_arguments)]
    fn draw_exam_values(
        &self,
        draw: &mut Draw<'_, '_>,
        position: (f32, f32),
        bar_w: f32,
        songs: &[DanSong],
        best: Option<&crate::dan_result::DanBest>,
        slot: i32,
        long: bool,
        elapsed_ms: f64,
    ) {
        let data = &self.layout["contents"];
        let values = &data["exam_values"];
        let Some(texture) = &self.exam_value else {
            return;
        };
        let count = songs.len();
        let block_w = texture.width as f32;
        let start_x = number(values, "start_x");
        let threshold = number(
            values,
            if long {
                "scroll_from_long"
            } else {
                "scroll_from_short"
            },
        );
        let scrolling = count as f32 >= threshold;
        let total = count as f32 * block_w;
        let scroll_x = if scrolling {
            (elapsed_ms as f32 / 1000.0
                * number_s(&self.animation["contents"], "exam_scroll_px_per_s", 40.0))
            .rem_euclid(total)
        } else {
            0.0
        };
        let clip_x1 = position.0 + start_x;
        let clip_x2 = position.0 + bar_w - number(values, "clip_pad_right");
        if clip_x2 <= clip_x1 {
            return;
        }
        let fonts = &data["fonts"];
        draw.frame.with_clip(
            clip_x1 * draw.scale,
            position.1 * draw.scale,
            (clip_x2 - clip_x1) * draw.scale,
            texture.height as f32 * draw.scale,
            |frame| {
                let mut inner = Draw {
                    frame,
                    scale: draw.scale,
                    font: draw.font.as_deref_mut(),
                };
                for (index, song) in songs.iter().enumerate() {
                    let virtual_x = start_x + index as f32 * block_w;
                    let rel_x = if scrolling {
                        (virtual_x - scroll_x).rem_euclid(total)
                    } else {
                        virtual_x
                    };
                    for at in if scrolling {
                        vec![rel_x, rel_x - total]
                    } else {
                        vec![rel_x]
                    } {
                        if at + block_w <= start_x || at >= start_x + (clip_x2 - position.0) {
                            continue;
                        }
                        let block = add(position, (at, 0.0));
                        let (tint, shade) = ordinal_colors(&data["stamp_colors"], index);
                        inner.tex(Some(texture), block, tint, 1.0);
                        let value = song
                            .exams
                            .iter()
                            .find(|candidate| candidate.slot == slot)
                            .map_or_else(|| "--".to_owned(), |exam| exam.red_value.to_string());
                        inner.text_string_visible(
                            &ordinal(index + 1),
                            add(block, point(&values["ordinal"])),
                            number(fonts, "ordinal"),
                            texture.width as f32,
                            WHITE,
                            shade,
                        );
                        inner.text_number(
                            &value,
                            add(add(block, point(&values["value"])), (0.0, NUMBER_INK_NUDGE)),
                            number(fonts, "number_big"),
                            texture.width as f32,
                            (0.5, 0.5),
                            BLACK,
                            CLEAR,
                        );
                        // standard_dan_contents_draw.lua:501-502: this song's best for the exam,
                        // "--" when the record has no entry for it.
                        let best_value = best_song_amount(best, slot, index)
                            .map_or_else(|| "--".to_owned(), |amount| amount.to_string());
                        inner.text_number(
                            &best_value,
                            add(add(block, point(&values["best"])), (0.0, NUMBER_INK_NUDGE)),
                            number(fonts, "number_small"),
                            texture.width as f32,
                            (0.5, 0.5),
                            BLACK,
                            CLEAR,
                        );
                    }
                }
            },
        );
    }

    /// Script.lua drawMenu and flight(): the boards fly in from the screen's sides.
    fn draw_menu(&self, draw: &mut Draw<'_, '_>, _resolution: (f32, f32), anim: DanStageAnim) {
        let menu = &self.layout["menu"];
        let cfg = &self.animation["menu"];
        let ring = &cfg["ring_pulse"];
        let pulse = number(ring, "base")
            + number(ring, "amp")
                * ((anim.menu_elapsed_ms as f32 / 1000.0) * number_s(ring, "rad_per_s", 5.0)).sin();
        let (left, right, exit_alpha) = flight(&self.animation, anim);
        let card_grow = number(menu, "card_grow");
        let card_shade = number(menu, "card_shade");
        let exit_grow = number(menu, "exit_grow");
        let exit_shade = number(menu, "exit_shade");
        let hover = anim.menu_hover;
        let off_x = number(cfg, "off_x_px");
        let cy = number(menu, "card_cy");
        // Script.lua menuEntries: the Standard board, the Pagoda board, then the exit pill.
        let cards = [
            (
                0usize,
                -1.0,
                left,
                &self.standard_title,
                &self.standard_desc,
            ),
            (1usize, 1.0, right, &self.pagoda_title, &self.pagoda_desc),
        ];
        for (index, side, flight, title, desc) in cards {
            let cx = card_center(menu, index) + side * off_x * flight;
            let scale = 1.0 + card_grow * hover[index];
            let shade = card_shade + (1.0 - card_shade) * hover[index];
            if let Some(hover_art) = &self.menu_card_hover {
                draw.scaled(hover_art, (cx, cy), scale, WHITE, hover[index] * pulse);
            }
            if let Some(card) = &self.menu_card[index] {
                draw.scaled(card, (cx, cy), scale, grey(shade), 1.0);
            }
            self.draw_band_text(draw, (cx, cy), scale, title, desc);
        }
        let exit_cx = number(menu, "exit_cx");
        let exit_cy = number(menu, "exit_cy");
        let scale = 1.0 + exit_grow * hover[2];
        let shade = exit_shade + (1.0 - exit_shade) * hover[2];
        if let Some(hover_art) = &self.menu_exit_hover {
            draw.scaled(
                hover_art,
                (exit_cx, exit_cy),
                scale,
                WHITE,
                hover[2] * pulse * exit_alpha,
            );
        }
        if let Some(exit) = &self.menu_exit {
            draw.scaled(exit, (exit_cx, exit_cy), scale, grey(shade), exit_alpha);
        }
        if exit_alpha > 0.001 {
            let width = (number(menu, "exit_w") - number(menu, "exit_text_inset")) * scale;
            let points = number(&self.layout["fonts"], "menu_exit") * scale;
            let gs = draw.scale;
            // Script.lua textNudge: the padded box is folded back so the label sits centred.
            let line = draw.font.as_deref().map_or(0.0, |font| {
                font.body_height(open_taiko_text_size(points) * gs) / gs
            });
            let nudge = ((line + 25.0 - line.ceil()) / 2.0).floor() - 1.0;
            if let Some(font) = draw.font.as_deref_mut() {
                draw_panel_text(
                    font,
                    draw.frame,
                    &self.exit_title,
                    (exit_cx, exit_cy + nudge * scale),
                    (0.5, 0.5),
                    points,
                    width,
                    (WHITE, CLEAR),
                    1.0,
                    gs,
                );
            }
        }
    }

    /// `drawBandText`: title and wrapped description as one block in the board's text band.
    fn draw_band_text(
        &self,
        draw: &mut Draw<'_, '_>,
        (cx, cy): (f32, f32),
        scale: f32,
        title: &str,
        desc: &str,
    ) {
        let menu = &self.layout["menu"];
        let fonts = &self.layout["fonts"];
        let Some(font) = draw.font.as_deref_mut() else {
            return;
        };
        // The board's own scale multiplies the block's sizes and offsets; the glyph calls still
        // render at the frame's scale, so their positions stay in skin pixels.
        let s = scale;
        let gs = draw.scale;
        let title_size = open_taiko_text_size(number(fonts, "menu_title")) * s;
        let desc_size = open_taiko_text_size(number(fonts, "menu_desc")) * s;
        let desc_w = number(menu, "desc_w") * s;
        let title_h = font.body_height(title_size * gs) / gs;
        let desc_h = font.body_height(desc_size * gs) / gs;
        let gap = number(menu, "title_gap") * s;
        let lines = wrap_lines(font, desc, desc_w * gs, desc_size * gs);
        let block_h = title_h + gap + lines.len() as f32 * desc_h;
        let band_cy = cy
            + ((number(menu, "band_top") + number(menu, "band_bottom")) / 2.0
                - number(menu, "card_h") / 2.0)
                * s;
        let mut y = band_cy - block_h / 2.0;
        let ink = color(&self.layout["colors"]["ink_color"], BLACK);
        draw_panel_text(
            font,
            draw.frame,
            title,
            (cx, y),
            (0.5, 0.0),
            number(fonts, "menu_title") * s,
            desc_w,
            (ink, CLEAR),
            1.0,
            gs,
        );
        y += title_h + gap;
        for (index, line) in lines.iter().enumerate() {
            draw_panel_text(
                font,
                draw.frame,
                line,
                (cx, y + index as f32 * desc_h),
                (0.5, 0.0),
                number(fonts, "menu_desc") * s,
                desc_w,
                (ink, CLEAR),
                1.0,
                gs,
            );
        }
    }

    /// `standard_dan.lua` M.draw's confirm block.
    pub(crate) fn draw_confirm(
        &self,
        frame: &mut Frame,
        scale: f32,
        resolution: (f32, f32),
        confirm: DanConfirmView,
        font: Option<&mut GlyphFont>,
    ) {
        let mut draw = Draw { frame, scale, font };
        let data = &self.layout["confirm"];
        let duration = if confirm.closing {
            self.confirm_close_ms()
        } else {
            self.confirm_open_ms()
        };
        let raw = (confirm.elapsed_ms / duration.max(1.0)).clamp(0.0, 1.0) as f32;
        let anim = if confirm.closing { 1.0 - raw } else { raw };
        let ease = 1.0 - (1.0 - anim) * (1.0 - anim);
        let veil_opacity = number(data, "veil_opacity").clamp(0.0, 1.0) * ease;
        if veil_opacity > 0.0 {
            for y in (0..resolution.1.ceil() as usize).step_by(self.veil.height.max(1)) {
                for x in (0..resolution.0.ceil() as usize).step_by(self.veil.width.max(1)) {
                    self.veil.blit_with_opacity(
                        draw.frame,
                        0,
                        0,
                        self.veil.width,
                        self.veil.height,
                        x as f32 * draw.scale,
                        y as f32 * draw.scale,
                        self.veil.width as f32 * draw.scale,
                        self.veil.height as f32 * draw.scale,
                        veil_opacity,
                    );
                }
            }
        }
        let (cx, cy) = (resolution.0 / 2.0, resolution.1 / 2.0);
        let pw = self.paper.width as f32;
        let ph = self.paper.height as f32;
        let half = (pw / 2.0 * ease).floor();
        let open_x0 = cx - half;
        let open_x1 = cx + half;
        if half > 0.0 {
            let src_x = (pw / 2.0).floor() as usize - half as usize;
            let src_w = (half * 2.0) as usize;
            self.paper.blit(
                draw.frame,
                src_x,
                0,
                src_w.min(self.paper.width.saturating_sub(src_x)),
                self.paper.height,
                open_x0 * draw.scale,
                (cy - ph / 2.0) * draw.scale,
                half * 2.0 * draw.scale,
                ph * draw.scale,
            );
        }
        let size = number(data, "button_scale");
        let bw = number(data, "button_w") * size;
        let bh = number(data, "button_h") * size;
        let gap = number(data, "button_gap");
        let count = self.confirm.len();
        let total = count as f32 * bw + (count - 1) as f32 * gap;
        let btn_y = cy + number(data, "button_dy");
        let choice = confirm.choice.min(count.saturating_sub(1));
        let rects = self.confirm_rects(resolution, count);
        if anim >= 1.0 {
            let sel_x = cx - total / 2.0 + choice as f32 * (bw + gap) + bw / 2.0;
            let sy = (number(data, "hover_src_y") as usize).min(self.hover.height);
            let hw = self.hover.width as f32 * size;
            let hh = (self.hover.height - sy) as f32 * size;
            draw.frame.with_opacity(1.0, |frame| {
                self.hover.blit_linear(
                    frame,
                    0,
                    sy,
                    self.hover.width,
                    self.hover.height - sy,
                    (sel_x - hw / 2.0) * draw.scale,
                    (btn_y - hh / 2.0) * draw.scale,
                    hw * draw.scale,
                    hh * draw.scale,
                );
            });
        }
        for (index, [x, y, r, b]) in rects.into_iter().enumerate() {
            let Some(texture) = self.confirm.get(index) else {
                continue;
            };
            let x0 = x.max(open_x0);
            let x1 = r.min(open_x1);
            if x1 <= x0 {
                continue;
            }
            let src_x = ((x0 - x) / size).floor().max(0.0) as usize;
            let src_w = (((x1 - x0) / size).ceil().max(1.0) as usize)
                .min(texture.width.saturating_sub(src_x));
            draw.frame.with_opacity(1.0, |frame| {
                texture.blit_linear(
                    frame,
                    src_x,
                    0,
                    src_w,
                    texture.height,
                    x0 * draw.scale,
                    (btn_y - bh / 2.0) * draw.scale,
                    src_w as f32 * size * draw.scale,
                    (b - y) * draw.scale,
                );
            });
        }
        let Some(font) = draw.font.as_deref_mut() else {
            return;
        };
        let text_size = open_taiko_text_size(number(&self.layout["fonts"], "confirm"));
        let ink = font.measure_text(&self.question, text_size * draw.scale) / draw.scale;
        let title_width = ink + number(data, "title_pad");
        let fade =
            ((half * 2.0 - title_width) / number(data, "title_fade_px").max(1.0)).clamp(0.0, 1.0);
        if fade > 0.0 {
            // `textNudge`: the glyph box carries 25 px of bottom padding, so a "center" anchor sits
            // the ink high unless the line's own box is folded back in.
            let line = font.body_height(text_size * draw.scale) / draw.scale;
            let nudge = ((line + 25.0 - line.ceil()) / 2.0).floor() - 1.0;
            let y = cy - ph / 2.0 + number(data, "title_dy") + nudge;
            let ink_color = color(&self.layout["colors"]["confirm_color"], BLACK);
            let outline = color(&self.layout["colors"]["confirm_outline_color"], WHITE);
            draw.frame.with_opacity(fade, |frame| {
                draw_panel_text(
                    font,
                    frame,
                    &self.question,
                    (cx, y),
                    (0.5, 0.5),
                    number(&self.layout["fonts"], "confirm"),
                    pw - number(data, "title_inset"),
                    (ink_color, outline),
                    1.0,
                    draw.scale,
                );
            });
        }
        for x in [open_x0, open_x1] {
            draw.center(&self.roller, (x, cy));
        }
    }

    fn confirm_rects(&self, (w, h): (f32, f32), count: usize) -> Vec<[f32; 4]> {
        let data = &self.layout["confirm"];
        let bw = number(data, "button_w") * number(data, "button_scale");
        let bh = number(data, "button_h") * number(data, "button_scale");
        let gap = number(data, "button_gap");
        let x = (w - count as f32 * bw - (count - 1) as f32 * gap) / 2.0;
        let y = (h - bh) / 2.0 + number(data, "button_dy");
        (0..count)
            .map(|i| {
                let x = x + i as f32 * (bw + gap);
                [x, y, x + bw, y + bh]
            })
            .collect()
    }

    pub(crate) fn confirm_buttons(&self, resolution: (f32, f32)) -> Vec<f32> {
        self.confirm_rects(resolution, self.confirm.len())
            .into_iter()
            .flat_map(|[x, y, r, b]| {
                [
                    x / resolution.0,
                    y / resolution.1,
                    r / resolution.0,
                    b / resolution.1,
                ]
            })
            .collect()
    }
}

/// Script.lua `flight()`: 0 = the board at rest, 1 = off screen on its side, plus the exit pill's
/// opacity. Returns the left board, the right board and the pill.
fn flight(animation: &Value, anim: DanStageAnim) -> (f32, f32, f32) {
    let cfg = &animation["menu"];
    let slide_in = number_f64(cfg, "slide_in_s", 0.55);
    let slide_out = number_f64(cfg, "slide_out_s", 0.38);
    let stagger = number_f64(cfg, "card_stagger_s", 0.09);
    let overshoot = number_f64(cfg, "overshoot", 1.15) as f32;
    let exit_fade = number_f64(cfg, "exit_fade_s", 0.3);
    let exit_start = number_f64(cfg, "exit_fade_start", 0.6);
    if !anim.menu_out {
        let t = (anim.menu_elapsed_ms - anim.menu_delay_ms) / 1000.0;
        let left = 1.0 - ease_out_back(span(t, 0.0, slide_in), overshoot);
        let right = 1.0 - ease_out_back(span(t, stagger, slide_in), overshoot);
        let exit = ease_out_quad(span(t, slide_in * exit_start, exit_fade));
        (left, right, exit)
    } else {
        let t = anim.menu_elapsed_ms / 1000.0;
        let left = span(t, stagger, slide_out).powi(3);
        let right = span(t, 0.0, slide_out).powi(3);
        let exit = 1.0 - ease_out_quad(span(t, 0.0, exit_fade));
        (left, right, exit)
    }
}

fn span(t: f64, start: f64, duration: f64) -> f32 {
    if duration <= 0.0 {
        return 1.0;
    }
    ((t - start) / duration).clamp(0.0, 1.0) as f32
}

fn ease_out_back(t: f32, overshoot: f32) -> f32 {
    let u = t - 1.0;
    1.0 + u * u * ((overshoot + 1.0) * u + overshoot)
}

fn ease_out_quad(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

fn ease(mode: &str, curve: &str, t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0) as f32;
    if mode.eq_ignore_ascii_case("IN") {
        return match curve.to_ascii_uppercase().as_str() {
            "CUBIC" => t * t * t,
            "SINE" => 1.0 - (t * std::f32::consts::FRAC_PI_2).cos(),
            "EXPO" => {
                if t <= 0.0 {
                    0.0
                } else {
                    2.0f32.powf(10.0 * t - 10.0)
                }
            }
            "LINEAR" => t,
            _ => t * t,
        };
    }
    match curve.to_ascii_uppercase().as_str() {
        "LINEAR" => t,
        "SINE" => (t * std::f32::consts::FRAC_PI_2).sin(),
        "CUBIC" => 1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t),
        "EXPO" => 1.0 - 2.0f32.powf(-10.0 * t),
        _ => ease_out_quad(t),
    }
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

fn card_center(menu: &Value, index: usize) -> f32 {
    menu["card_cx"]
        .as_array()
        .and_then(|values| values.get(index))
        .and_then(Value::as_f64)
        .unwrap_or(if index == 0 { 600.0 } else { 1320.0 }) as f32
}

fn grey(shade: f32) -> u32 {
    let value = (shade.clamp(0.0, 1.0) * 255.0).round() as u32;
    BLACK | (value << 16) | (value << 8) | value
}

/// `COLOR:CreateColorFromHex`: "AARRGGBB" (or "RRGGBB", opaque) as 0xAARRGGBB.
fn speed_color(value: Option<&str>, default: u32) -> u32 {
    let Some(text) = value else { return default };
    let text = text.trim().trim_start_matches('#');
    match text.len() {
        8 => u32::from_str_radix(text, 16).unwrap_or(default),
        6 => u32::from_str_radix(text, 16)
            .map(|rgb| BLACK | rgb)
            .unwrap_or(default),
        _ => default,
    }
}

fn exam_of(songs: &[DanSong], slot: i32) -> Option<&DanExam> {
    songs
        .iter()
        .flat_map(|song| &song.exams)
        .find(|exam| exam.slot == slot)
}

/// `dan_best_play:GetExam(slot)[0]`: a global exam's recorded best ("--" = -1 on the PC).
fn best_amount(best: Option<&crate::dan_result::DanBest>, slot: i32) -> Option<i32> {
    let best = best.filter(|best| best.saved)?;
    best.exams
        .iter()
        .find(|exam| i32::from(exam.slot) == slot)
        .and_then(|exam| exam.amounts.first().copied())
        .filter(|amount| *amount >= 0)
}

/// `dan_best_play:GetExam(slot)[song index]`: one song's recorded individually-examined best.
fn best_song_amount(
    best: Option<&crate::dan_result::DanBest>,
    slot: i32,
    index: usize,
) -> Option<i32> {
    let best = best.filter(|best| best.saved)?;
    best.exams
        .iter()
        .find(|exam| i32::from(exam.slot) == slot)
        .and_then(|exam| exam.amounts.get(index).copied())
        .filter(|amount| *amount >= 0)
}

/// `standard_dan.lua`'s `select_pulse` counter: it bounces between `from` and `to` every `dur_ms`.
fn select_pulse(elapsed_ms: f64, from: f32, to: f32, dur_ms: f64) -> f32 {
    if dur_ms <= 0.0 {
        return to;
    }
    let phase = (elapsed_ms.max(0.0) / dur_ms).fract() as f32;
    let triangle = 1.0 - (1.0 - 2.0 * phase).abs();
    from + (to - from) * triangle
}

fn number(data: &Value, key: &str) -> f32 {
    data[key]
        .as_f64()
        .unwrap_or_default()
        .clamp(-1_000_000.0, 1_000_000.0) as f32
}

fn number_f64(data: &Value, key: &str, default: f64) -> f64 {
    data[key].as_f64().unwrap_or(default)
}

fn number_s(data: &Value, key: &str, default: f32) -> f32 {
    data[key].as_f64().map_or(default, |value| value as f32)
}

fn list(data: &Value, key: &str, default: &[f32]) -> Vec<f32> {
    data[key]
        .as_array()
        .map(|values| {
            values
                .iter()
                .map(|value| value.as_f64().unwrap_or(0.0) as f32)
                .collect()
        })
        .unwrap_or_else(|| default.to_vec())
}

fn point(data: &Value) -> (f32, f32) {
    (number(data, "x"), number(data, "y"))
}

fn add((x, y): (f32, f32), (dx, dy): (f32, f32)) -> (f32, f32) {
    (x + dx, y + dy)
}

fn ordinal(n: usize) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

fn ordinal_colors(settings: &Value, i: usize) -> (u32, u32) {
    let colors = settings["list"].as_array();
    let tint = colors
        .and_then(|colors| colors.get(i).or_else(|| colors.last()))
        .map_or(WHITE, |c| color(c, WHITE));
    let shade = number(settings, "outline_shade").clamp(0.0, 1.0);
    (tint, crate::dan_result::shade_color(tint, shade))
}

#[cfg(test)]
mod tests;
