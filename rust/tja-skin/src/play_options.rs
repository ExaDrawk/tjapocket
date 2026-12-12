//! CActPlayOption: current OpenTaiko and v0.5.2.1 (Nijiiro) layouts.
use crate::{
    config::{SkinConfig, SkinFormat},
    fonts::SkinFonts,
    numbers, texture,
};
use std::{collections::HashMap, path::Path};
use tja_render::{font::GlyphFont, Frame, Texture};

pub const OPTION_DEFAULTS: [i32; 13] = [1, 0, 0, 0, 2, 0, 0, 0, 0, 5, 0, 0, 1];
const CAPS: [i32; 13] = [16, 3, 2, 3, 5, 3, 2, 2, 2, 16, 10000, 3, 2];
const LABELS: [&str; 13] = [
    "はやさ",
    "ドロン",
    "あべこべ",
    "ランダム",
    "タイミング",
    "厳密",
    "ゲームタイプ",
    "ゲームモード",
    "オート",
    "再生速度",
    "音色",
    "余分なモード",
    "ボイス",
];
/// Single catalog for Android settings, native play options and audio lookup.
#[derive(Clone, Debug)]
pub struct HitSoundChoice {
    pub id: String,
    pub label: String,
    pub directory: std::path::PathBuf,
}
pub fn hit_sound_entries(dir: &Path) -> Vec<HitSoundChoice> {
    let Some(system) = dir
        .parent()
        .filter(|p| p.file_name().is_some_and(|n| n == "System"))
    else {
        return vec![];
    };
    let Some(root) = system.parent() else {
        return vec![];
    };
    fn children(parent: &Path) -> Vec<std::path::PathBuf> {
        let Ok(canonical) = parent.canonicalize() else {
            return vec![];
        };
        let policy = std::fs::read_to_string(parent.join(".tjapocket-folders")).ok();
        let mut dirs = std::fs::read_dir(parent)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name().is_some_and(|n| {
                        !n.to_string_lossy()
                            .chars()
                            .any(|c| c.is_control() || matches!(c, '=' | ':' | '\\'))
                    })
                    && tja_core::content_folder_enabled(
                        policy.as_deref(),
                        &p.file_name().unwrap().to_string_lossy(),
                    )
                    && p.canonicalize()
                        .ok()
                        .and_then(|p| p.parent().map(Path::to_owned))
                        == Some(canonical.clone())
            })
            .collect::<Vec<_>>();
        dirs.sort();
        dirs
    }
    fn name(path: &Path) -> String {
        let n = path.file_name().unwrap().to_string_lossy();
        if n.starts_with("_tjapocket_source_") {
            n.split_once("__").map(|(_, v)| v).unwrap_or(&n).into()
        } else {
            n.into_owned()
        }
    }
    fn has_audio(path: &Path) -> bool {
        std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .any(|e| {
                let p = e.path();
                p.is_file()
                    && p.canonicalize().ok().is_some_and(|p| {
                        path.canonicalize()
                            .ok()
                            .is_some_and(|root| p.starts_with(root))
                    })
                    && p.file_stem().is_some_and(|n| {
                        matches!(
                            n.to_string_lossy().to_ascii_lowercase().as_str(),
                            "dong" | "ka"
                        )
                    })
                    && p.extension().is_some_and(|n| {
                        matches!(
                            n.to_string_lossy().to_ascii_lowercase().as_str(),
                            "wav" | "ogg" | "mp3" | "flac" | "m4a" | "aac"
                        )
                    })
            })
    }
    let mut entries = vec![];
    for skin in children(system)
        .into_iter()
        .filter(|p| p.join("SkinConfig.ini").is_file())
    {
        let values = crate::read_kv_ini(&skin.join("SkinConfig.ini"));
        let owner = values
            .get("Name")
            .or_else(|| values.get("name"))
            .cloned()
            .unwrap_or_else(|| name(&skin));
        let standard = skin.join("Sounds/Taiko");
        let banks = std::iter::once((standard, "標準".to_owned())).chain(
            children(&skin.join("Global/HitSounds"))
                .into_iter()
                .map(|p| {
                    let label = name(&p);
                    (p, label)
                }),
        );
        for (bank, label) in banks.filter(|(p, _)| has_audio(p)) {
            let Ok(asset) = bank.canonicalize() else {
                continue;
            };
            if !skin
                .canonicalize()
                .ok()
                .is_some_and(|s| asset.starts_with(s))
            {
                continue;
            }
            let relative = bank
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            entries.push(HitSoundChoice {
                id: format!("@content/{relative}"),
                label: format!("{owner} / {label}"),
                directory: asset,
            });
        }
    }
    for bank in children(&root.join("Global/HitSounds"))
        .into_iter()
        .filter(|p| p.join("HitSounds.json").is_file() || p.join("Metadata.json").is_file())
    {
        entries.push(HitSoundChoice {
            id: bank.file_name().unwrap().to_string_lossy().into_owned(),
            label: name(&bank),
            directory: bank,
        });
    }
    entries
}
/// Shared ordering for the option row and audio bank lookup.
pub fn hit_sound_choices(dir: &Path) -> Vec<std::path::PathBuf> {
    hit_sound_entries(dir)
        .into_iter()
        .map(|e| e.directory)
        .collect()
}

pub(crate) const SPEEDS: [&str; 16] = [
    "0.5", "1.0", "1.1", "1.2", "1.3", "1.4", "1.5", "1.6", "1.7", "1.8", "1.9", "2.0", "2.5",
    "3.0", "3.5", "4.0",
];
const LEGACY_ROWS: [usize; 8] = [0, 1, 2, 3, 7, 8, 12, 10];

#[derive(Clone, Debug)]
pub struct PlayOptions {
    pub values: [i32; 13],
    pub custom_scroll: Option<f32>,
    pub custom_rate: Option<f64>,
    pub row: usize,
    legacy: bool,
    hit_sounds: Vec<String>,
    opened_ms: Option<f64>,
    closing_ms: Option<f64>,
}

impl PlayOptions {
    pub fn new(legacy: bool) -> Self {
        Self {
            custom_scroll: None,
            custom_rate: None,
            values: OPTION_DEFAULTS,
            row: 0,
            legacy,
            hit_sounds: Vec::new(),
            opened_ms: None,
            closing_ms: None,
        }
    }
    pub fn load_hit_sounds(&mut self, dir: &Path) {
        self.hit_sounds = hit_sound_entries(dir)
            .into_iter()
            .map(|entry| entry.label)
            .collect();
    }
    pub fn restore(&mut self, encoded: &str) -> bool {
        let Ok(mut values) = encoded
            .split(',')
            .map(str::parse::<i32>)
            .collect::<Result<Vec<_>, _>>()
        else {
            return false;
        };
        if values.len() == 12 {
            values.push(1);
        }
        if values.len() != CAPS.len()
            || values
                .iter()
                .zip(CAPS)
                .any(|(&v, cap)| !(0..cap).contains(&v))
        {
            return false;
        }
        self.values.copy_from_slice(&values);
        true
    }
    pub fn encode(&self) -> String {
        self.values
            .iter()
            .map(i32::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }
    pub fn scroll_speed(&self) -> f32 {
        if let Some(speed) = self.custom_scroll {
            return speed;
        }
        SPEEDS[self.values[0] as usize]
            .parse()
            .expect("static scroll speeds")
    }
    pub fn song_speed(&self) -> f64 {
        self.custom_rate
            .unwrap_or(0.5 + self.values[9] as f64 * 0.1)
    }
    pub fn active(&self) -> bool {
        self.opened_ms.is_some()
    }
    pub fn update(&mut self, now_ms: f64) {
        if now_ms.is_finite() && self.closing_ms.is_some_and(|start| now_ms - start >= 300.0) {
            self.opened_ms = None;
            self.closing_ms = None;
            self.row = 0;
        }
    }
    pub fn open(&mut self, now_ms: f64) -> bool {
        if self.active() || !now_ms.is_finite() {
            return false;
        }
        self.row = 0;
        self.opened_ms = Some(now_ms);
        self.closing_ms = None;
        true
    }
    pub fn rows(&self) -> usize {
        if self.legacy {
            8
        } else {
            12
        }
    }
    fn index(&self, row: usize) -> usize {
        if self.legacy {
            LEGACY_ROWS[row]
        } else {
            row
        }
    }
    /// 0/1 rim: value; 2/3 keyboard: row; 4 face: next/finish; 5 back: finish.
    pub fn input(&mut self, command: i32, now_ms: f64) -> bool {
        self.update(now_ms);
        let Some(start) = self.opened_ms else {
            return false;
        };
        if !now_ms.is_finite() || self.closing_ms.is_some() {
            return false;
        }
        match command {
            0 | 1 => {
                let index = self.index(self.row);
                if index >= CAPS.len() || CAPS[index] == 1 {
                    return false;
                }
                let cap = if self.legacy && index == 1 {
                    2
                } else if index == 10 {
                    self.hit_sounds.len().max(1) as i32
                } else {
                    CAPS[index]
                };
                self.values[index] =
                    (self.values[index] + if command == 0 { -1 } else { 1 }).rem_euclid(cap);
            }
            2 | 3 => {
                self.row = (self.row as i32 + if command == 2 { -1 } else { 1 })
                    .rem_euclid(self.rows() as i32) as usize
            }
            4 if now_ms - start >= 300.0 => {
                if self.row + 1 < self.rows() {
                    self.row += 1;
                } else {
                    self.closing_ms = Some(now_ms);
                }
            }
            5 => self.closing_ms = Some(now_ms),
            _ => return false,
        }
        true
    }
    pub fn offset_y(&self, now_ms: f64) -> f32 {
        let open = ((now_ms - self.opened_ms.unwrap_or(now_ms)).max(0.0) / 6.0)
            .floor()
            .min(50.0) as f32;
        let close = self.closing_ms.map_or(0.0, |s| {
            ((now_ms - s).max(0.0) / 6.0).floor().min(50.0) as f32
        });
        (if open < 30.0 {
            410.0 - open * 18.0
        } else {
            -80.0 + (open - 30.0) * 4.0
        }) + if close < 20.0 {
            -close * 3.0
        } else {
            20.0 + (close - 20.0) * 16.0
        }
    }
    pub fn value_text(&self, index: usize) -> String {
        let n = self.values.get(index).copied().unwrap_or(0) as usize;
        let text: String = match index {
            0 => SPEEDS[n].into(),
            1 if !self.legacy => ["しない", "ドロン", "ステルス"][n].into(),
            1 | 2 | 8 => ["しない", "する"][n.min(1)].into(),
            12 => ["なし", "あり"][n.min(1)].into(),
            3 => ["なし", "きまぐれ", "でたらめ"][n].into(),
            4 => ["緩い", "易しい", "通常", "厳しい", "過酷"][n].into(),
            5 => ["しない", "厳密", "無難"][n].into(),
            6 => ["太鼓", "コンガ"][n].into(),
            7 => ["なし", "特訓モード"][n].into(),
            9 => format!("{:.1}", self.song_speed()),
            10 => self
                .hit_sounds
                .get(n)
                .cloned()
                .unwrap_or_else(|| "標準".into()),
            11 => ["しない", "雪崩", "掃海"][n].into(),
            _ => "使用不可".into(),
        };
        texture::localized_text(&text)
    }
    /// Android settings and skinned options share the same values and limits.
    pub fn settings_rows(&self) -> Vec<(String, usize, Vec<String>)> {
        (0..CAPS.len())
            .map(|index| {
                let cap = if index == 10 {
                    self.hit_sounds.len().max(1)
                } else {
                    CAPS[index] as usize
                };
                let choices = (0..cap)
                    .map(|n| {
                        let mut option = self.clone();
                        option.values[index] = n as i32;
                        option.value_text(index)
                    })
                    .collect();
                (texture::localized_text(LABELS[index]), index, choices)
            })
            .collect()
    }
    fn value_color(&self, index: usize) -> u32 {
        match index {
            4 => [0xFF32CD32, 0xFF9ACD32, 0xFFFFFFFF, 0xFFFFA500, 0xFFFF0000]
                [self.values[4] as usize],
            5 if self.values[5] > 0 => {
                if self.values[5] == 1 {
                    0xFFFF0000
                } else {
                    0xFF32CD32
                }
            }
            9 if self.values[9] != 5 => {
                if self.values[9] < 5 {
                    0xFF32CD32
                } else {
                    0xFFFF0000
                }
            }
            _ => 0xFFFFFFFF,
        }
    }
    pub fn multipliers(&self) -> (f64, f64) {
        let speed = self.song_speed().min(2.0);
        let timing = self.values[4] as f64 - 2.0;
        let justice = self.values[5];
        let score = speed.powf(1.3).min(1.0)
            * if justice == 2 { 0.6 } else { 1.0 }
            * (1.0 + timing * 0.2).min(1.0);
        let coins = if speed <= 1.0 {
            speed.powf(1.3)
        } else {
            speed.powf(0.7)
        } * match justice {
            1 => 1.3,
            2 => 0.5,
            _ => 1.0,
        } * (1.0 + timing * 0.2)
            * (1.0 + 0.1 * (self.values[1] * self.values[1]) as f64);
        (score.min(1.0), coins)
    }
}

pub struct PlayOptionSkin {
    panel: Option<Texture>,
    select: Option<Texture>,
    font: Option<GlyphFont>,
    legacy: bool,
    size: f32,
    label: (f32, f32),
    value: (f32, f32),
    interval: (f32, f32),
    label_interval_y: f32,
    select_offset: (f32, f32),
    mults: [(f32, f32); 2],
    texts: HashMap<(String, u32), Texture>,
}

impl PlayOptionSkin {
    pub fn load(dir: &Path) -> Self {
        let config = SkinConfig::load(dir).unwrap_or_default();
        let legacy = config.format() == SkinFormat::OpenTaiko05;
        let first = |key: &str, default: f32| {
            config
                .get(key)
                .and_then(|v| v.split(',').next()?.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .unwrap_or(default)
        };
        let point = |key: &str, default: (f32, f32)| {
            let v: Vec<f32> = config
                .get(key)
                .unwrap_or("")
                .split(',')
                .filter_map(|p| p.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite())
                .collect();
            (
                v.first().copied().unwrap_or(default.0),
                v.get(1).copied().unwrap_or(default.1),
            )
        };
        let base = dir.join("Graphics/3_SongSelect/Difficulty_Select");
        Self {
            panel: texture::from_file(&base.join("Difficulty_Option.png")).ok(),
            select: texture::from_file(&base.join("Difficulty_Option_Select.png")).ok(),
            font: SkinFonts::load(dir, &config).main,
            legacy,
            size: if legacy {
                13.0
            } else {
                first("SongSelect_Option_Font_Scale", 20.0)
            }
            .clamp(1.0, 128.0)
                * (4.0 / 3.0),
            // Retain v0.5 actor defaults while allowing skins to align both columns.
            label: (
                first(
                    "SongSelect_Option_OptionType_X",
                    if legacy { 16.0 } else { 24.0 },
                ),
                first(
                    "SongSelect_Option_OptionType_Y",
                    if legacy { 379.0 } else { 140.0 },
                ),
            ),
            value: (
                first(
                    "SongSelect_Option_Value_X",
                    if legacy { 200.0 } else { 300.0 },
                ),
                first(
                    "SongSelect_Option_Value_Y",
                    if legacy { 375.0 } else { 140.0 },
                ),
            ),
            interval: point(
                "SongSelect_Option_Interval",
                (0.0, if legacy { 40.7 } else { 62.0 }),
            ),
            label_interval_y: point(
                "SongSelect_Option_Interval",
                (0.0, if legacy { 40.8 } else { 62.0 }),
            )
            .1,
            select_offset: if legacy {
                (0.0, 0.0)
            } else {
                point("SongSelect_Option_Select_Offset", (0.0, -429.0))
            },
            mults: [
                (
                    first("SongSelect_Option_ModMults1_X", 162.0),
                    first("SongSelect_Option_ModMults1_Y", 17.0),
                ),
                (
                    first("SongSelect_Option_ModMults2_X", 162.0),
                    first("SongSelect_Option_ModMults2_Y", 78.0),
                ),
            ],
            texts: HashMap::new(),
        }
    }
    pub fn legacy(&self) -> bool {
        self.legacy
    }
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        frame: &mut Frame,
        text: &str,
        color: u32,
        x: f32,
        y: f32,
        gs: f32,
        centered: bool,
        xs: f32,
    ) {
        let key = (text.to_owned(), color);
        if !self.texts.contains_key(&key) {
            let Some(font) = self.font.as_mut() else {
                return;
            };
            let pad = 2.0;
            let width = (font.measure_text(text, self.size).ceil() + pad * 2.0) as usize;
            let height = (font.line_height(self.size).ceil() + pad * 2.0) as usize;
            let mut pixels = vec![0; width * height];
            numbers::draw_outlined_text(
                font,
                &mut Frame::new(&mut pixels, width, height),
                text,
                width as f32 / 2.0,
                pad,
                self.size,
                color,
                0xFF000000,
                self.size / 12.0,
            );
            self.texts
                .insert(key.clone(), Texture::from_argb(width, height, pixels));
        }
        let t = &self.texts[&key];
        let width = t.width as f32 * gs * xs;
        t.blit(
            frame,
            0,
            0,
            t.width,
            t.height,
            x * gs - if centered { width / 2.0 } else { 0.0 },
            y * gs,
            width,
            t.height as f32 * gs,
        );
    }
    pub fn draw(&mut self, frame: &mut Frame, gs: f32, options: &PlayOptions, now_ms: f64) {
        if !options.active() {
            return;
        }
        let y = options.offset_y(now_ms);
        let Some(panel) = &self.panel else {
            return;
        };
        let width = if self.legacy {
            panel.width
        } else {
            panel.width / 2
        };
        panel.blit(
            frame,
            0,
            0,
            width,
            panel.height,
            0.0,
            y * gs,
            width as f32 * gs,
            panel.height as f32 * gs,
        );
        if let Some(select) = &self.select {
            select.blit(
                frame,
                0,
                0,
                width.min(select.width),
                select.height,
                (self.select_offset.0 + options.row as f32 * self.interval.0) * gs,
                (y + self.select_offset.1 + options.row as f32 * self.interval.1) * gs,
                width as f32 * gs,
                select.height as f32 * gs,
            );
        }
        if !self.legacy {
            let (score, coins) = options.multipliers();
            for (i, text) in [
                format!("スコア乗数：{score:.2}"),
                format!("コイン乗数：{coins:.2}"),
            ]
            .iter()
            .enumerate()
            {
                self.text(
                    frame,
                    text,
                    0xFFFFFFFF,
                    self.mults[i].0,
                    self.mults[i].1 + y,
                    gs,
                    true,
                    1.0,
                );
            }
        }
        for row in 0..options.rows() {
            let index = options.index(row);
            let label_y = self.label.1 + row as f32 * self.label_interval_y;
            self.text(
                frame,
                &texture::localized_text(LABELS[index]),
                0xFFFFFFFF,
                self.label.0 + row as f32 * self.interval.0,
                label_y + y,
                gs,
                false,
                0.96,
            );
            self.text(
                frame,
                &options.value_text(index),
                options.value_color(index),
                self.value.0 + row as f32 * self.interval.0,
                self.value.1 + y + row as f32 * self.interval.1,
                gs,
                true,
                1.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configured_legacy_option_columns_share_each_row_baseline() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple");
        let skin = PlayOptionSkin::load(&dir);
        assert!(skin.legacy());
        for row in 0..8 {
            assert_eq!(
                skin.label.1 + row as f32 * skin.label_interval_y,
                skin.value.1 + row as f32 * skin.interval.1,
            );
        }
    }

    #[test]
    fn source_rows_values_and_counters() {
        for legacy in [false, true] {
            let mut o = PlayOptions::new(legacy);
            assert!(o.open(1000.0));
            assert_eq!(o.offset_y(1000.0), 410.0);
            assert_eq!(o.offset_y(1174.0), -112.0);
            assert_eq!(o.offset_y(1180.0), -80.0);
            assert_eq!(o.offset_y(1300.0), 0.0);
            assert!(!o.input(4, 1299.0));
            assert!(o.input(0, 1100.0));
            assert_eq!(o.values[0], 0);
            assert!(o.input(0, 1101.0));
            assert_eq!(o.values[0], 15);
            assert!(o.input(2, 1300.0));
            assert_eq!(o.row, o.rows() - 1);
            assert!(o.input(4, 1301.0));
            assert!(!o.input(1, 1302.0));
            assert_eq!(o.offset_y(1421.0), 20.0);
            o.update(1600.0);
            assert!(o.active());
            o.update(1601.0);
            assert!(!o.active());
            assert_eq!(o.row, 0);
        }
    }
    #[test]
    fn legacy_autoplay_and_voice_rows_are_editable_and_persist() {
        let mut o = PlayOptions::new(true);
        o.open(0.0);
        for _ in 0..5 {
            assert!(o.input(4, 300.0));
        }
        assert_eq!(o.index(o.row), 8);
        assert!(o.input(1, 301.0));
        assert_eq!(o.values[8], 1);
        assert!(o.input(4, 302.0));
        assert!(o.input(1, 303.0));
        assert_eq!(o.values[12], 0);
        assert_eq!(o.value_text(o.index(o.row)), "なし");
        o.input(5, 304.0);
        o.update(604.0);
        assert_eq!(o.values[8], 1);
        assert!(o.open(700.0));
        assert_eq!(o.values[8], 1);
        assert_eq!(o.values[12], 0);
        let mut restored = PlayOptions::new(true);
        assert!(restored.restore(&o.encode()));
        assert_eq!(restored.values[12], 0);
        assert!(restored.restore("1,0,0,0,2,0,0,0,0,5,0,0"));
        assert_eq!(
            restored.values[12], 1,
            "old preferences retain enabled voices"
        );
    }
    #[test]
    fn sound_row_cycles_actual_banks_and_keeps_the_name() {
        for legacy in [false, true] {
            let mut options = PlayOptions::new(legacy);
            options.hit_sounds = vec!["Taiko".into(), "Wood".into(), "Bell".into()];
            options.open(0.0);
            options.row = if legacy { 7 } else { 10 };
            assert_eq!(options.value_text(10), "Taiko");
            assert!(options.input(1, 301.0));
            assert_eq!(options.values[10], 1);
            assert_eq!(options.value_text(10), "Wood");
            assert!(options.input(0, 302.0));
            assert!(options.input(0, 303.0));
            assert_eq!(options.value_text(10), "Bell");
            let encoded = options.encode();
            assert!(options.restore(&encoded));
            assert_eq!(options.values[10], 2);
        }
    }
    #[test]
    fn option_persistence_rejects_invalid_values_without_overwriting() {
        let mut o = PlayOptions::new(false);
        let before = o.encode();
        for value in [
            "",
            "0,0",
            "16,0,0,0,2,0,0,0,0,5,0,0",
            "1,0,0,0,2,0,0,0,-1,5,0,0",
        ] {
            assert!(!o.restore(value));
            assert_eq!(o.encode(), before);
        }
        o.values[8] = 1;
        let encoded = o.encode();
        assert!(o.restore(&encoded));
        assert_eq!(o.values[8], 1);
        assert_eq!(o.multipliers(), (1.0, 1.0));
    }

    #[test]
    fn current_uses_one_player_half_while_legacy_draws_its_entire_sheet() {
        for legacy in [false, true] {
            let mut skin = PlayOptionSkin::load(Path::new("__missing_skin__"));
            skin.legacy = legacy;
            skin.panel = Some(Texture::from_argb(
                4,
                1,
                vec![0xFFFF0000, 0xFFFF0000, 0xFF0000FF, 0xFF0000FF],
            ));
            let mut options = PlayOptions::new(legacy);
            options.open(0.0);
            let mut pixels = vec![0xFF00FF00; 4];
            skin.draw(&mut Frame::new(&mut pixels, 4, 1), 1.0, &options, 300.0);
            assert_eq!(
                pixels,
                if legacy {
                    vec![0xFFFF0000, 0xFFFF0000, 0xFF0000FF, 0xFF0000FF]
                } else {
                    vec![0xFFFF0000, 0xFFFF0000, 0xFF00FF00, 0xFF00FF00]
                }
            );
        }
    }
}

#[cfg(test)]
mod shared_hit_sound_tests {
    use super::*;
    #[test]
    fn cross_skin_catalog_labels_selection_and_folder_policy_agree() {
        let root = std::env::temp_dir().join(format!("shared-hit-sounds-{}", std::process::id()));
        for name in ["A", "B"] {
            let skin = root.join("System").join(name);
            std::fs::create_dir_all(skin.join("Sounds/Taiko")).unwrap();
            std::fs::write(
                skin.join("SkinConfig.ini"),
                format!("Name={name} Skin\nResolution=1280,720"),
            )
            .unwrap();
            std::fs::write(skin.join("Sounds/Taiko/dong.wav"), b"sound").unwrap();
        }
        let extra = root.join("System/B/Global/HitSounds/Wood");
        std::fs::create_dir_all(&extra).unwrap();
        std::fs::write(extra.join("ka.ogg"), b"sound").unwrap();
        let global = root.join("Global/HitSounds/Global Bank");
        std::fs::create_dir_all(&global).unwrap();
        std::fs::write(global.join("HitSounds.json"), b"{}").unwrap();
        let skin = root.join("System/A");
        let entries = hit_sound_entries(&skin);
        assert_eq!(
            entries.iter().map(|e| e.label.as_str()).collect::<Vec<_>>(),
            vec![
                "A Skin / 標準",
                "B Skin / 標準",
                "B Skin / Wood",
                "Global Bank"
            ]
        );
        // With no explicit selection, the skin's own bank wins over another
        // skin and over a global bank.
        assert_eq!(
            SkinConfig::load(&skin)
                .unwrap()
                .global_directory(&skin, "HitSounds"),
            Some(root.join("System/A/Sounds/Taiko").canonicalize().unwrap())
        );
        std::fs::write(
            root.join(".tjapocket-content.ini"),
            "HitSounds=@content/System/B/Sounds/Taiko\n",
        )
        .unwrap();
        assert_eq!(
            SkinConfig::load(&skin)
                .unwrap()
                .global_directory(&skin, "HitSounds"),
            Some(root.join("System/B/Sounds/Taiko").canonicalize().unwrap())
        );
        std::fs::write(root.join("System/.tjapocket-folders"), "default=0\n").unwrap();
        assert_eq!(hit_sound_entries(&skin).len(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
}
