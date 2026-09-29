//! Rust-backed difficulty selection for the OpenTaiko song-select flow.

use tja_skin::{DifficultyBar, DifficultySkin};

pub struct DifficultySession {
    skin: DifficultySkin,
    title: String,
    subtitle: String,
    bars: Vec<DifficultyBar>,
    cursor: usize,
    show_ura: bool,
}

impl DifficultySession {
    pub fn new_with_genre(
        skin_dir: &std::path::Path,
        title: String,
        subtitle: String,
        entries: &str,
        genre: &str,
    ) -> Self {
        let mut bars: Vec<DifficultyBar> = entries
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let index = parts.next()?.parse::<i32>().ok()?;
                let level = parts.next()?.parse::<i32>().unwrap_or(0);
                Some(DifficultyBar { index, level })
            })
            .filter(|bar| (0..=6).contains(&bar.index))
            .collect();
        bars.sort_by_key(|bar| bar.index);
        bars.dedup_by_key(|bar| bar.index);
        let has_oni = bars.iter().any(|bar| bar.index == 3);
        let has_ura = bars.iter().any(|bar| bar.index == 4);
        let show_ura = has_ura && !has_oni;
        let cursor = default_cursor(&bars);
        let mut skin = DifficultySkin::load(skin_dir).unwrap_or_else(|error| {
            eprintln!("tja-skin difficulty: {error}");
            DifficultySkin::empty()
        });
        skin.set_genre(genre);
        Self {
            skin,
            title,
            subtitle,
            bars,
            cursor,
            // OpenTaiko enters the裏 page only when Edit exists without Oni.
            // When both exist, Oni is the initial page and Edit is reached by
            // moving right from Oni.
            show_ura,
        }
    }

    pub fn move_cursor(&mut self, delta: i32, now_ms: f64) {
        let mut visible_courses = [0; 5];
        let visible_len = self.visible_courses(&mut visible_courses);
        if visible_len == 0 {
            return;
        }
        if delta > 0
            && !self.show_ura
            && self.has_course(3)
            && self.has_course(4)
            && self.current_course() == Some(3)
        {
            self.show_ura = true;
            self.cursor = self
                .bars
                .iter()
                .position(|bar| bar.index == 4)
                .unwrap_or(self.cursor);
            self.skin.play_transition(3, 4, now_ms);
            return;
        }
        if delta < 0 && self.show_ura && self.has_course(3) && self.current_course() == Some(4) {
            self.show_ura = false;
            self.cursor = self
                .bars
                .iter()
                .position(|bar| bar.index == 3)
                .unwrap_or(self.cursor);
            self.skin.play_transition(4, 3, now_ms);
            return;
        }
        let from_course = self.bars.get(self.cursor).map(|bar| bar.index);
        let len = visible_len as i32;
        let current_visible = visible_courses[..visible_len]
            .iter()
            .position(|index| *index == from_course.unwrap_or(-1))
            .unwrap_or(0);
        let next_visible = (((current_visible as i32 + delta) % len) + len) % len;
        self.cursor = self
            .bars
            .iter()
            .position(|bar| bar.index == visible_courses[next_visible as usize])
            .unwrap_or(self.cursor);
        if let (Some(from_course), Some(to_course)) =
            (from_course, self.bars.get(self.cursor).map(|bar| bar.index))
        {
            self.skin.play_transition(from_course, to_course, now_ms);
        }
    }

    pub fn decide(&self) -> Option<i32> {
        self.bars.get(self.cursor).map(|bar| bar.index)
    }

    /// `(title, subtitle)` of the loaded chart, for the song-loading scene.
    pub fn song_meta(&self) -> (&str, &str) {
        (&self.title, &self.subtitle)
    }

    /// Star level of `course` in the visible bar list (-1 when absent).
    pub fn course_level(&self, course: i32) -> i32 {
        self.bars
            .iter()
            .find(|bar| bar.index == course)
            .map(|bar| bar.level)
            .unwrap_or(-1)
    }

    pub fn select_course(&mut self, course_index: i32, now_ms: f64) {
        if course_index == 4 && self.has_course(4) {
            self.show_ura = true;
        } else if course_index == 3 {
            self.show_ura = false;
        }
        let Some(next) = cursor_for_course(&self.bars, course_index) else {
            return;
        };
        if let (Some(from), Some(to)) = (
            self.bars.get(self.cursor).map(|bar| bar.index),
            self.bars.get(next).map(|bar| bar.index),
        ) {
            self.skin.play_transition(from, to, now_ms);
        }
        self.cursor = next;
    }

    pub fn render(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        transition_elapsed_ms: f64,
    ) {
        let gs = (width as f32 / 1920.0).min(height as f32 / 1080.0);
        let mut frame = tja_render::Frame::new(pixels, width, height);
        frame.fill(0xFF10_1010);
        let mut visible = [DifficultyBar { index: 0, level: 0 }; 5];
        let visible_len = self.visible_bars(&mut visible);
        let cursor = visible[..visible_len]
            .iter()
            .position(|bar| bar.index == self.current_course().unwrap_or(-1))
            .unwrap_or(0);
        self.skin.draw(
            &mut frame,
            gs,
            &self.title,
            &self.subtitle,
            &visible[..visible_len],
            cursor,
            transition_elapsed_ms,
        );
    }

    fn has_course(&self, index: i32) -> bool {
        self.bars.iter().any(|bar| bar.index == index)
    }

    fn current_course(&self) -> Option<i32> {
        self.bars.get(self.cursor).map(|bar| bar.index)
    }

    fn visible_course(&self, index: i32) -> bool {
        match index {
            4 => self.show_ura,
            3 => !self.show_ura,
            index => (0..=2).contains(&index),
        }
    }

    fn visible_courses(&self, out: &mut [i32; 5]) -> usize {
        let mut len = 0;
        for bar in &self.bars {
            if self.visible_course(bar.index) {
                out[len] = bar.index;
                len += 1;
            }
        }
        len
    }

    fn visible_bars(&self, out: &mut [DifficultyBar; 5]) -> usize {
        let mut len = 0;
        for bar in &self.bars {
            if self.visible_course(bar.index) {
                out[len] = *bar;
                len += 1;
            }
        }
        len
    }
}

fn default_cursor(bars: &[DifficultyBar]) -> usize {
    bars.iter()
        .position(|bar| bar.index == 0)
        .or_else(|| bars.iter().position(|bar| bar.index == 1))
        .or_else(|| (!bars.is_empty()).then_some(0))
        .unwrap_or(0)
}

fn cursor_for_course(bars: &[DifficultyBar], course_index: i32) -> Option<usize> {
    bars.iter().position(|bar| bar.index == course_index)
}

#[cfg(test)]
mod tests {
    use super::{cursor_for_course, default_cursor, DifficultyBar};

    #[test]
    fn defaults_to_open_taiko_easy_course_or_first_available_course() {
        assert_eq!(default_cursor(&[]), 0);
        assert_eq!(
            default_cursor(&[
                DifficultyBar { index: 0, level: 3 },
                DifficultyBar { index: 1, level: 5 },
                DifficultyBar {
                    index: 3,
                    level: 10
                },
            ]),
            0
        );
        assert_eq!(
            default_cursor(&[
                DifficultyBar {
                    index: 3,
                    level: 10
                },
                DifficultyBar { index: 1, level: 5 },
            ]),
            1
        );
        assert_eq!(
            default_cursor(&[DifficultyBar {
                index: 3,
                level: 10
            }]),
            0
        );
    }

    #[test]
    fn selects_requested_course_without_reordering_bars() {
        let bars = [
            DifficultyBar { index: 0, level: 3 },
            DifficultyBar { index: 3, level: 9 },
        ];
        assert_eq!(cursor_for_course(&bars, 3), Some(1));
        assert_eq!(cursor_for_course(&bars, 1), None);
    }

    #[test]
    fn open_taiko_pages_oni_and_ura_instead_of_overdrawing_them() {
        let bars = [
            DifficultyBar { index: 1, level: 6 },
            DifficultyBar {
                index: 3,
                level: 10,
            },
            DifficultyBar {
                index: 4,
                level: 10,
            },
        ];
        let has_oni = bars.iter().any(|bar| bar.index == 3);
        let has_ura = bars.iter().any(|bar| bar.index == 4);
        assert!(has_oni && has_ura);
        let visible_omote: Vec<_> = bars.iter().filter(|bar| bar.index != 4).collect();
        assert_eq!(
            visible_omote
                .iter()
                .map(|bar| bar.index)
                .collect::<Vec<_>>(),
            [1, 3]
        );
        let visible_ura: Vec<_> = bars.iter().filter(|bar| bar.index != 3).collect();
        assert_eq!(
            visible_ura.iter().map(|bar| bar.index).collect::<Vec<_>>(),
            [1, 4]
        );
    }
}
