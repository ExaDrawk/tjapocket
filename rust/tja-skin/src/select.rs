//! Song select skin: background, genre bars and selection frame laid out by
//! SongSelectConfig.ini's 9-slot coordinates (OpenTaiko CStageSongSelect).

use tja_render::font::draw_text;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::texture;

const GENRE_BACKGROUND_COUNT: usize = 11;
const GENRE_BACKGROUND_FADE_MS: f64 = 600.0;
const GENRE_BACKGROUND_SCROLL_PX_PER_SEC: f32 = 60.0;

/// One song row shown in the bar list.
#[derive(Clone, Debug)]
pub struct SongBar {
    pub title: String,
    /// Index into the skin's Bar_Genre textures (wraps around).
    pub genre: usize,
    /// Highest course level in the song (0 = unknown).
    pub level: i32,
    /// ASCII course label of the displayed difficulty (ONI/URA/DAN/...).
    pub course: String,
    /// Course index (0=EASY..4=URA, 5=DAN, 6=TOWER) driving the label colour.
    pub course_index: i32,
}

/// OpenTaiko course label colours (index 0..6).
pub fn course_color(index: i32) -> u32 {
    match index {
        0 => 0xFF66_CC66, // EASY  (green)
        1 => 0xFFFF_CC44, // NORMAL (gold)
        2 => 0xFFFF_9944, // HARD  (orange)
        3 => 0xFFFF_5544, // ONI   (red)
        4 => 0xFFCC_66FF, // URA   (purple)
        5 => 0xFF66_66FF, // DAN   (blue)
        _ => 0xFF66_CCCC, // TOWER (teal)
    }
}

#[cfg(test)]
mod tests {
    use super::genre_index;

    #[test]
    fn maps_tja_genres_to_open_taiko_backgrounds() {
        assert_eq!(genre_index("Anime"), 1);
        assert_eq!(genre_index("ゲームバラエティ"), 2);
        assert_eq!(genre_index("Namco Original"), 3);
        assert_eq!(genre_index("ボーカロイド"), 7);
        assert_eq!(genre_index("10"), 10);
        assert_eq!(genre_index("unknown"), 0);
    }
}

/// OpenTaiko's built-in genre-to-texture mapping used by the song-select
/// backdrop and genre bars. Numeric values are accepted for old callers that
/// already normalized the TJA metadata.
pub fn genre_index(genre: &str) -> usize {
    let value = genre.trim();
    if let Ok(index) = value.parse::<usize>() {
        return index.min(GENRE_BACKGROUND_COUNT - 1);
    }
    match value.to_ascii_lowercase().as_str() {
        "anime" | "アニメ" => 1,
        "game" | "ゲーム" | "ゲームバラエティ" | "game variety" => 2,
        "namco" | "ナムコオリジナル" | "namco original" => 3,
        "classic" | "クラシック" => 4,
        "variety" | "バラエティ" => 5,
        "kids" | "キッズ" => 6,
        "vocaloid" | "ボーカロイド" => 7,
        "recent" | "最近遊んだ曲" => 8,
        _ => 0,
    }
}

pub struct SelectSkin {
    pub background: Texture,
    /// GenreBackground_0..10 textures. Missing files remain empty so custom
    /// skins can provide only the categories they support.
    pub genre_backgrounds: Vec<Option<Texture>>,
    pub bar_select: Option<Texture>,
    /// Bar_Genre_0..N textures (948x138 strips in SimpleStyle).
    pub bar_genres: Vec<Texture>,
    /// Per-slot centre X in skin space (SongSelect_Bar_X).
    pub slot_x: Vec<f32>,
    /// Per-slot centre Y (SongSelect_Bar_Y).
    pub slot_y: Vec<f32>,
    /// Bar_Select top-left position + size (SongSelect_Bar_Select + native).
    pub select_pos: (f32, f32),
    pub select_size: Option<(f32, f32)>,
    /// Default bar size when no genre art exists (Bar_Genre native size).
    pub bar_size: (f32, f32),
    /// Song title offset inside the bar (SongSelect_Bar_Title_Offset).
    pub title_offset: (f32, f32),
    /// Difficulty_Star.png (21x21) — one star per level point.
    pub difficulty_star: Option<Texture>,
    bg_genre_index: Option<usize>,
    bg_previous_genre_index: Option<usize>,
    bg_genre_swap_ms: f64,
}

impl SelectSkin {
    /// No-skin fallback: paints a dark background and skips bars.
    pub fn empty() -> SelectSkin {
        SelectSkin {
            background: Texture::solid(4, 4, 0xFF10_10_10),
            genre_backgrounds: Vec::new(),
            bar_select: None,
            bar_genres: Vec::new(),
            slot_x: Vec::new(),
            slot_y: Vec::new(),
            select_pos: (0.0, 0.0),
            select_size: None,
            bar_size: (948.0, 138.0),
            title_offset: (474.0, 93.0),
            difficulty_star: None,
            bg_genre_index: None,
            bg_previous_genre_index: None,
            bg_genre_swap_ms: 0.0,
        }
    }

    pub fn load(dir: &std::path::Path) -> Result<SelectSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/3_SongSelect");

        let mut bar_genres = Vec::new();
        let mut genre_index = 0usize;
        loop {
            match texture::from_file(&base.join(format!("Bar_Genre/Bar_Genre_{genre_index}.png"))) {
                Ok(t) => {
                    let size = (t.width as f32, t.height as f32);
                    bar_genres.push(t);
                    let _ = size;
                    genre_index += 1;
                }
                Err(_) => break,
            }
        }

        let slot_list = |key: &str| -> Vec<f32> {
            config
                .get(key)
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().parse::<f32>().unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default()
        };

        let slot_x = slot_list("SongSelect_Bar_X");
        let slot_y = slot_list("SongSelect_Bar_Y");

        let select_pos = config
            .get("SongSelect_Bar_Select")
            .map(|v| {
                let parts: Vec<f32> =
                    v.split(',').map(|s| s.trim().parse().unwrap_or(0.0)).collect();
                (parts.first().copied().unwrap_or(0.0), parts.get(1).copied().unwrap_or(0.0))
            })
            .unwrap_or((0.0, 0.0));

        let bar_size = (
            bar_genres.first().map(|t| t.width as f32).unwrap_or(948.0),
            bar_genres.first().map(|t| t.height as f32).unwrap_or(138.0),
        );

        let genre_backgrounds = (0..GENRE_BACKGROUND_COUNT)
            .map(|index| {
                texture::from_file(
                    &base.join(format!("Genre_Background/GenreBackground_{index}.png")),
                )
                .ok()
            })
            .collect();

        let title_offset = config
            .get("SongSelect_Bar_Title_Offset")
            .map(|v| {
                let parts: Vec<f32> =
                    v.split(',').map(|s| s.trim().parse().unwrap_or(0.0)).collect();
                (parts.first().copied().unwrap_or(0.0), parts.get(1).copied().unwrap_or(0.0))
            })
            .unwrap_or((474.0, 93.0));

        Ok(SelectSkin {
            background: texture::from_file(&base.join("Background.png"))
                .map_err(|e| e.to_string())?,
            genre_backgrounds,
            bar_select: texture::from_file(&base.join("Bar_Select.png")).ok(),
            bar_genres,
            slot_x,
            slot_y,
            select_pos,
            select_size: None,
            bar_size,
            title_offset,
            difficulty_star: texture::from_file(
                &base.join("Difficulty_Select/Difficulty_Star.png"),
            )
            .ok(),
            bg_genre_index: None,
            bg_previous_genre_index: None,
            bg_genre_swap_ms: 0.0,
        })
    }

    fn draw_genre_backdrop(&mut self, frame: &mut Frame, gs: f32, genre: usize, now_ms: f64) {
        if self.bg_genre_index != Some(genre) {
            self.bg_previous_genre_index = self.bg_genre_index;
            self.bg_genre_index = Some(genre);
            self.bg_genre_swap_ms = now_ms;
        }

        if let Some(index) = self.bg_genre_index {
            Self::draw_tiled_genre_background(
                &self.genre_backgrounds,
                frame,
                gs,
                index,
                now_ms,
                1.0,
            );
        }

        let elapsed = (now_ms - self.bg_genre_swap_ms).max(0.0);
        if elapsed < GENRE_BACKGROUND_FADE_MS {
            if let Some(index) = self.bg_previous_genre_index {
                // OpenTaiko draws the new texture first and fades the old
                // texture over it during ctBackgroundFade.
                let opacity = ((GENRE_BACKGROUND_FADE_MS - elapsed).min(255.0) / 255.0)
                    .clamp(0.0, 1.0) as f32;
                Self::draw_tiled_genre_background(
                    &self.genre_backgrounds,
                    frame,
                    gs,
                    index,
                    now_ms,
                    opacity,
                );
            }
        } else {
            self.bg_previous_genre_index = None;
        }
    }

    fn draw_tiled_genre_background(
        backgrounds: &[Option<Texture>],
        frame: &mut Frame,
        gs: f32,
        index: usize,
        now_ms: f64,
        opacity: f32,
    ) {
        let Some(texture) = backgrounds.get(index).and_then(|texture| texture.as_ref()) else {
            return;
        };
        if texture.height == 0 {
            return;
        }
        let logical_height = 1080.0;
        let logical_width = 1920.0;
        let tile_width = texture.width as f32 * logical_height / texture.height as f32;
        if tile_width <= 0.0 {
            return;
        }
        let scroll = ((now_ms.max(0.0) as f32 / 1000.0) * GENRE_BACKGROUND_SCROLL_PX_PER_SEC)
            % tile_width;
        let mut x = -scroll;
        while x < logical_width {
            texture.blit_with_opacity(
                frame,
                0,
                0,
                texture.width,
                texture.height,
                x * gs,
                0.0,
                tile_width * gs,
                logical_height * gs,
                opacity,
            );
            x += tile_width;
        }
    }

    /// Draw the select screen. `cursor` is the selected song index; the centre
    /// slot (middle of the slot list) holds it, neighbours radiate outward.
    pub fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        songs: &[SongBar],
        cursor: usize,
        now_ms: f64,
    ) {
        self.background.blit(
            frame,
            0,
            0,
            self.background.width,
            self.background.height,
            0.0,
            0.0,
            frame.width as f32,
            frame.height as f32,
        );

        if let Some(song) = songs.get(cursor) {
            self.draw_genre_backdrop(frame, gs, song.genre, now_ms);
        }

        if self.slot_x.is_empty() || self.slot_y.is_empty() {
            return;
        }
        let center_slot = self.slot_y.len() / 2;

        // Selection frame under the bar contents. Bar_Select.png stacks two
        // frames vertically (normal / pressed); draw the top cell only.
        if let Some(select) = &self.bar_select {
            let (dw, dh) = self
                .select_size
                .unwrap_or((select.width as f32, select.height as f32 / 2.0));
            select.blit(
                frame,
                0,
                0,
                select.width,
                (select.height / 2).max(1),
                self.select_pos.0 * gs,
                self.select_pos.1 * gs,
                dw * gs,
                dh * gs,
            );
        }

        for (slot, sx) in self.slot_x.iter().enumerate() {
            let sy = match self.slot_y.get(slot) {
                Some(y) => y,
                None => continue,
            };
            let offset = slot as i64 - center_slot as i64;
            let song_index = cursor as i64 + offset;
            if song_index < 0 || song_index >= songs.len() as i64 {
                continue;
            }
            let song = &songs[song_index as usize];
            let tex = if self.bar_genres.is_empty() {
                continue;
            } else {
                &self.bar_genres[song.genre % self.bar_genres.len()]
            };
            let w = self.bar_size.0 * gs;
            let h = self.bar_size.1 * gs;
            let bar_left = sx * gs - w / 2.0;
            let bar_top = sy * gs - h / 2.0;
            tex.blit(frame, 0, 0, tex.width, tex.height, bar_left, bar_top, w, h);
            // Title at the bar's title offset (embedded 3x5 font, slice stage;
            // non-ASCII characters are skipped for now).
            let tx = bar_left / gs + self.title_offset.0;
            let ty = bar_top / gs + self.title_offset.1;
            draw_text(frame, &song.title, tx * gs, ty * gs, 3.0 * gs.max(0.5), 0xFFFFFFFF);
            // Difficulty line under the title: course colour + level stars.
            if !song.course.is_empty() {
                let color = course_color(song.course_index);
                let diff = if song.level > 0 {
                    format!("{} LV{}", song.course, song.level)
                } else {
                    song.course.clone()
                };
                draw_text(frame, &diff, tx * gs, (ty + 46.0) * gs, 3.0 * gs.max(0.5), color);
                if let Some(star) = &self.difficulty_star {
                    for i in 0..song.level.clamp(0, 10) {
                        let sxx = (tx + 160.0 + i as f32 * 26.0) * gs;
                        let syy = (ty + 42.0) * gs;
                        star.blit(
                            frame,
                            0,
                            0,
                            star.width,
                            star.height,
                            sxx,
                            syy,
                            star.width as f32 * gs,
                            star.height as f32 * gs,
                        );
                    }
                }
            }
        }

    }
}
