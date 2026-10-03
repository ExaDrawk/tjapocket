//! Rust-backed difficulty selection for the OpenTaiko song-select flow.

use crate::select_session::{SharedScoreStore, SharedSelectSession};
use tja_library::score_store::ScoreStore;
use tja_skin::{DifficultyBar, DifficultySkin};

pub struct DifficultySession {
    skin: DifficultySkin,
    title: String,
    subtitle: String,
    bars: Vec<DifficultyBar>,
    cursor: usize,
    show_ura: bool,
    /// Save file backing the Difficulty_Crown/ScoreRank marks; `chart_key` is
    /// the TJA path the store is keyed by.
    save: Option<SharedScoreStore>,
    chart_key: String,
    select_stage: Option<(SharedSelectSession, f64)>,
}

/// OpenTaiko `CSongSelectTableEntry` values for one chart (SaveFile.cs
/// L362-363): clear = `EClearStatus + 1` (0 = none..4 = all perfect) and
/// rank = `score_rank + 1` (0 = none..7).
fn table_state(store: &ScoreStore, chart_key: &str) -> ([i32; 5], [i32; 5]) {
    let mut clears = [0i32; 5];
    let mut ranks = [0i32; 5];
    if let Some(slots) = store.songs.get(chart_key) {
        for (course, best) in slots.iter().enumerate() {
            if let Some(best) = best {
                clears[course] = best.clear + 1;
                ranks[course] = best.rank + 1;
            }
        }
    }
    (clears, ranks)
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
                Some(DifficultyBar {
                    index,
                    level,
                    clear: 0,
                    rank: 0,
                })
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
            save: None,
            chart_key: String::new(),
            select_stage: None,
        }
    }

    /// Attach the persistent save file so available course cells draw
    /// OpenTaiko's `Difficulty_Crown` and `ScoreRank` marks (CActSelect
    /// 難易度選択画面 L364-399) from the chart's best records.
    pub fn attach_save(&mut self, store: SharedScoreStore, chart_key: &str) {
        self.chart_key = chart_key.to_string();
        self.save = Some(store);
    }

    pub fn move_cursor(&mut self, delta: i32, now_ms: f64) {
        if !now_ms.is_finite() || now_ms < tja_skin::difficulty::DIFFICULTY_CARD_ENTRY_COMPLETE_MS {
            return;
        }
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
            self.skin.start_bar_sway(now_ms);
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
            self.skin.start_bar_sway(now_ms);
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
        self.skin.start_bar_sway(now_ms);
    }

    pub fn decide(&self) -> Option<i32> {
        self.bars.get(self.cursor).map(|bar| bar.index)
    }

    pub fn begin_decision(&mut self, now_ms: f64) -> Option<i32> {
        if !now_ms.is_finite() || now_ms < tja_skin::difficulty::DIFFICULTY_CARD_ENTRY_COMPLETE_MS {
            return None;
        }
        let course = self.decide()?;
        self.skin.begin_menu_decision(now_ms);
        Some(course)
    }

    pub fn set_menu_loop_offset(&mut self, elapsed_ms: f64) {
        self.skin.set_menu_loop_offset(elapsed_ms);
    }

    pub fn resolution(&self) -> (usize, usize) {
        (
            self.skin.resolution.0 as usize,
            self.skin.resolution.1 as usize,
        )
    }

    /// Retain the actual select stage/clock, independent of Activity retirement.
    pub fn attach_select_stage(&mut self, select: SharedSelectSession, epoch_ms: f64) -> bool {
        if !epoch_ms.is_finite() || epoch_ms < 0.0 {
            return false;
        }
        let mut stage = select.lock().unwrap_or_else(|e| e.into_inner());
        if stage.resolution() != self.resolution() {
            return false;
        }
        stage.begin_difficulty(epoch_ms);
        drop(stage);
        self.select_stage = Some((select, epoch_ms));
        true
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
        self.skin.start_bar_sway(now_ms);
        self.cursor = next;
    }

    pub fn render(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        transition_elapsed_ms: f64,
    ) {
        let gs =
            (width as f32 / self.skin.resolution.0).min(height as f32 / self.skin.resolution.1);
        let mut frame = tja_render::Frame::new(pixels, width, height);
        frame.fill(0xFF10_1010);
        // CActSelect難易度選択画面 L336-360 walks every cell of the current
        // page and gray-tints the ones without a chart.
        let mut page = [DifficultyBar {
            index: 0,
            level: -1,
            clear: 0,
            rank: 0,
        }; 5];
        let page_len = self.visible_page(&mut page);
        let cursor = page[..page_len]
            .iter()
            .position(|bar| bar.index == self.current_course().unwrap_or(-1))
            .unwrap_or(0);
        if let Some((select, epoch_ms)) = &self.select_stage {
            let mut select = select.lock().unwrap_or_else(|e| e.into_inner());
            let cue = self.skin.menu_character_cue(transition_elapsed_ms);
            let course = self.current_course().unwrap_or(1).max(0) as usize;
            let now_ms = epoch_ms + transition_elapsed_ms;
            select.render_difficulty_underlay(
                frame.pixels,
                width,
                height,
                now_ms,
                transition_elapsed_ms,
                cue,
                course,
            );
            self.skin.draw_transition_overlay(
                &mut frame,
                gs,
                &self.title,
                &self.subtitle,
                &page[..page_len],
                cursor,
                transition_elapsed_ms,
            );
            select.render_difficulty_foreground(frame.pixels, width, height, now_ms, cue, course);
        } else {
            self.skin.draw(
                &mut frame,
                gs,
                &self.title,
                &self.subtitle,
                &page[..page_len],
                cursor,
                transition_elapsed_ms,
            );
        }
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

    /// Every cell of the current Oni/Ura page, with `level = -1` for courses
    /// the chart does not provide (the skin gray-tints those cells).
    fn visible_page(&self, out: &mut [DifficultyBar; 5]) -> usize {
        let (clears, ranks) = self
            .save
            .as_ref()
            .map(|store| {
                let store = store.lock().unwrap_or_else(|e| e.into_inner());
                table_state(&store, &self.chart_key)
            })
            .unwrap_or(([0; 5], [0; 5]));
        let mut len = 0;
        for course in 0..=4i32 {
            if self.visible_course(course) {
                out[len] = DifficultyBar {
                    index: course,
                    level: self.course_level(course),
                    clear: clears[course as usize],
                    rank: ranks[course as usize],
                };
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
    use super::{cursor_for_course, default_cursor, DifficultyBar, DifficultySession};
    use std::path::Path;

    #[test]
    fn retained_select_stage_rejects_invalid_epochs_and_keeps_the_valid_link() {
        let mut difficulty = DifficultySession::new_with_genre(
            Path::new("__missing_select_skin__"),
            String::new(),
            String::new(),
            "1\t3",
            "",
        );
        let select = std::sync::Arc::new(std::sync::Mutex::new(crate::SelectSession::new(
            Path::new("__missing_select_skin__"),
            Vec::new(),
        )));
        assert!(difficulty.attach_select_stage(select.clone(), 8400.0));
        assert!(!difficulty.attach_select_stage(select, f64::NAN));
        assert_eq!(difficulty.select_stage.as_ref().unwrap().1, 8400.0);
        for (width, height) in [(64, 36), (128, 72)] {
            let mut pixels = vec![0; width * height];
            difficulty.render(&mut pixels, width, height, 100.0);
            assert!(pixels.iter().all(|pixel| *pixel == 0xFF101010));
        }
    }

    #[test]
    fn user_difficulty_input_waits_for_the_delayed_source_entry_counter() {
        let mut session = DifficultySession::new_with_genre(
            Path::new("__missing_select_skin__"),
            String::new(),
            String::new(),
            "0\t3\n1\t5",
            "",
        );
        for now_ms in [0.0, 1255.0, 1510.0, 1934.999, f64::NAN] {
            session.move_cursor(1, now_ms);
            assert_eq!(session.decide(), Some(0));
            assert_eq!(session.begin_decision(now_ms), None);
        }
        session.move_cursor(1, 1935.0);
        assert_eq!(session.begin_decision(1935.0), Some(1));
    }

    #[test]
    fn nijiiro_difficulty_keeps_live_select_character_frames_after_entry_and_resize() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let select = std::sync::Arc::new(std::sync::Mutex::new(crate::SelectSession::new(
            &root,
            vec![crate::select_session::SelectEntry {
                title: "Live Select Stage".into(),
                genre: "Namco Original".into(),
                level: 3,
                course_index: 1,
                course: "NORMAL".into(),
                path: "/songs/live.tja".into(),
                audio: None,
                subtitle: String::new(),
                levels: [-1, 3, -1, -1, -1],
                bpm: 120,
                maker: String::new(),
            }],
        )));
        let mut before = vec![0; 1280 * 720];
        let mut after = before.clone();
        select
            .lock()
            .unwrap()
            .render(&mut before, 1280, 720, 8400.0);
        let mut difficulty = DifficultySession::new_with_genre(
            &root,
            "Live Select Stage".into(),
            String::new(),
            "1\t3",
            "Namco Original",
        );
        assert!(difficulty.attach_select_stage(select.clone(), 8400.0));
        difficulty.render(&mut before, 1280, 720, 2200.0);
        difficulty.render(&mut after, 1280, 720, 2420.0);
        let changed_character_pixels = (330..580)
            .flat_map(|y| (0..200).map(move |x| y * 1280 + x))
            .filter(|index| before[*index] != after[*index])
            .count();
        assert!(
            changed_character_pixels > 50,
            "a static preview freezes the menu actor"
        );
        let foreground_motion = (420..550)
            .flat_map(|y| (234..265).map(move |x| y * 1280 + x))
            .filter(|index| before[*index] != after[*index])
            .count();
        assert!(
            foreground_motion > 10,
            "legacy Donchan is painted above, not clipped by, Difficulty_Back"
        );
        assert_eq!(
            select.lock().unwrap().menu_character_epoch_ms(),
            Some(8400.0)
        );
        let mut resized = vec![0; 640 * 360];
        difficulty.render(&mut resized, 640, 360, 2442.0);
        assert!(resized.iter().filter(|pixel| **pixel != 0xFF101010).count() > 1000);
    }

    #[test]
    fn defaults_to_open_taiko_easy_course_or_first_available_course() {
        assert_eq!(default_cursor(&[]), 0);
        assert_eq!(
            default_cursor(&[
                DifficultyBar {
                    index: 0,
                    level: 3,
                    clear: 0,
                    rank: 0
                },
                DifficultyBar {
                    index: 1,
                    level: 5,
                    clear: 0,
                    rank: 0
                },
                DifficultyBar {
                    index: 3,
                    level: 10,
                    clear: 0,
                    rank: 0,
                },
            ]),
            0
        );
        assert_eq!(
            default_cursor(&[
                DifficultyBar {
                    index: 3,
                    level: 10,
                    clear: 0,
                    rank: 0,
                },
                DifficultyBar {
                    index: 1,
                    level: 5,
                    clear: 0,
                    rank: 0
                },
            ]),
            1
        );
        assert_eq!(
            default_cursor(&[DifficultyBar {
                index: 3,
                level: 10,
                clear: 0,
                rank: 0,
            }]),
            0
        );
    }

    #[test]
    fn selects_requested_course_without_reordering_bars() {
        let bars = [
            DifficultyBar {
                index: 0,
                level: 3,
                clear: 0,
                rank: 0,
            },
            DifficultyBar {
                index: 3,
                level: 9,
                clear: 0,
                rank: 0,
            },
        ];
        assert_eq!(cursor_for_course(&bars, 3), Some(1));
        assert_eq!(cursor_for_course(&bars, 1), None);
    }

    #[test]
    fn open_taiko_pages_oni_and_ura_instead_of_overdrawing_them() {
        let bars = [
            DifficultyBar {
                index: 1,
                level: 6,
                clear: 0,
                rank: 0,
            },
            DifficultyBar {
                index: 3,
                level: 10,
                clear: 0,
                rank: 0,
            },
            DifficultyBar {
                index: 4,
                level: 10,
                clear: 0,
                rank: 0,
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

    #[test]
    fn visible_page_keeps_missing_courses_as_gray_cells() {
        let session = DifficultySession::new_with_genre(
            Path::new("__missing_select_skin__"),
            "T".into(),
            String::new(),
            "3\t10\n0\t3\n",
            "",
        );
        let mut page = [DifficultyBar {
            index: 0,
            level: -1,
            clear: 0,
            rank: 0,
        }; 5];
        let len = session.visible_page(&mut page);
        assert_eq!(
            &page[..len],
            &[
                DifficultyBar {
                    index: 0,
                    level: 3,
                    clear: 0,
                    rank: 0
                },
                DifficultyBar {
                    index: 1,
                    level: -1,
                    clear: 0,
                    rank: 0,
                },
                DifficultyBar {
                    index: 2,
                    level: -1,
                    clear: 0,
                    rank: 0,
                },
                DifficultyBar {
                    index: 3,
                    level: 10,
                    clear: 0,
                    rank: 0,
                },
            ],
            "the omote page draws Normal/Hard cells grayed like OpenTaiko"
        );
        let cursor = page[..len]
            .iter()
            .position(|bar| bar.index == session.decide().unwrap_or(-1))
            .unwrap_or(0);
        assert_eq!(cursor, 0, "the cursor resolves over the gray page");
    }

    #[test]
    fn ura_pages_swap_the_fourth_gray_cell_instead_of_drawing_both() {
        let session = DifficultySession::new_with_genre(
            Path::new("__missing_select_skin__"),
            "T".into(),
            String::new(),
            "4\t9\n1\t5\n",
            "",
        );
        let mut page = [DifficultyBar {
            index: 0,
            level: -1,
            clear: 0,
            rank: 0,
        }; 5];
        let len = session.visible_page(&mut page);
        assert_eq!(
            &page[..len],
            &[
                DifficultyBar {
                    index: 0,
                    level: -1,
                    clear: 0,
                    rank: 0,
                },
                DifficultyBar {
                    index: 1,
                    level: 5,
                    clear: 0,
                    rank: 0
                },
                DifficultyBar {
                    index: 2,
                    level: -1,
                    clear: 0,
                    rank: 0,
                },
                DifficultyBar {
                    index: 4,
                    level: 9,
                    clear: 0,
                    rank: 0
                },
            ],
            "only Edit fills the fourth cell while the裏 page is shown"
        );
    }

    #[test]
    fn course_moves_sway_the_selection_cursor_with_ctbaranime() {
        let dir = Path::new("../../app/src/main/assets/open-taiko");
        let mut session = DifficultySession::new_with_genre(
            dir,
            "MADA".into(),
            String::new(),
            "0\t3\n1\t5\n3\t10\n",
            "Anime",
        );
        let (width, height) = (1920, 1080);
        let render_at = |session: &mut DifficultySession, elapsed_ms: f64| {
            let mut pixels = vec![0xFF10_1010; width * height];
            session.render(&mut pixels, width, height, elapsed_ms);
            pixels
        };
        // The sway counter clamps at 180 long before this frame, so the
        // cursor rests at its configured position.
        session.move_cursor(1, 2_000.0);
        let settled = render_at(&mut session, 3_000.0);
        // Restarting ctBarAnime puts the cursor at the sin(90°) sway peak.
        session.move_cursor(1, 2_910.0);
        let swaying = render_at(&mut session, 3_000.0);
        assert_ne!(
            settled, swaying,
            "ctBarAnime must shift the selection cursor during a course move"
        );
    }

    #[test]
    fn visible_page_stamps_the_save_file_crown_and_rank_table() {
        use crate::select_session::SharedScoreStore;
        use std::path::Path;
        use std::sync::{Arc, Mutex};
        use tja_library::score_store::ScoreStore;
        let store: SharedScoreStore = Arc::new(Mutex::new(ScoreStore::default()));
        // Oni all perfect at 1M: table clear 4, rank 7 (SaveFile.cs L362-363).
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result("/songs/mada.tja", 3, 10, 1_000_000, 999, 0, 0, true, false);
        // Normal cleared with misses at 800k: table clear 2, rank 4.
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result("/songs/mada.tja", 1, 5, 800_000, 50, 0, 5, true, false);

        let mut session = DifficultySession::new_with_genre(
            Path::new("__missing_select_skin__"),
            "MADA".into(),
            String::new(),
            "1	5
3	10
",
            "Anime",
        );
        let mut page = [DifficultyBar {
            index: 0,
            level: -1,
            clear: 0,
            rank: 0,
        }; 5];
        session.visible_page(&mut page);
        assert_eq!(page[1].clear, 0, "no save attached yet");
        session.attach_save(Arc::clone(&store), "/songs/mada.tja");
        let len = session.visible_page(&mut page);
        let normal = page[..len].iter().find(|bar| bar.index == 1).unwrap();
        let oni = page[..len].iter().find(|bar| bar.index == 3).unwrap();
        assert_eq!(normal.clear, 2);
        assert_eq!(normal.rank, 4);
        assert_eq!(oni.clear, 4, "all perfect");
        assert_eq!(oni.rank, 7, "1M rank tier");
        // Courses the chart does not provide keep the no-record values.
        assert_eq!(
            page[..len].iter().find(|bar| bar.index == 0).unwrap().clear,
            0
        );
    }
}
