//! Rust-backed difficulty selection for the OpenTaiko song-select flow.

use crate::select_session::{SharedScoreStore, SharedSelectSession};
use tja_library::score_store::ScoreStore;
use tja_skin::play_options::{PlayOptionSkin, PlayOptions};
use tja_skin::{DifficultyBar, DifficultySkin};

pub struct DifficultySession {
    skin: DifficultySkin,
    option_skin: PlayOptionSkin,
    options: PlayOptions,
    title: String,
    subtitle: String,
    base_bpm: f64,
    bars: Vec<DifficultyBar>,
    /// OpenTaiko rows: 0 = close, 1 = play options, 2..6 = courses.
    cursor: usize,
    special_course: Option<i32>,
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
    if let Some(slots) = store.course_bests(chart_key) {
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
        let cursor = 0;
        let mut skin = DifficultySkin::load(skin_dir).unwrap_or_else(|error| {
            eprintln!("tja-skin difficulty: {error}");
            DifficultySkin::empty()
        });
        skin.set_genre(genre);
        skin.prewarm_title_glyphs(&title, &subtitle);
        let option_skin = PlayOptionSkin::load(skin_dir);
        let mut options = PlayOptions::new(option_skin.legacy());
        options.load_hit_sounds(skin_dir);
        Self {
            skin,
            option_skin,
            options,
            title,
            subtitle,
            base_bpm: 0.0,
            bars,
            cursor,
            special_course: None,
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
        if let Ok(bytes) = std::fs::read(chart_key) {
            if let Ok(song) = tja_core::parse_with(
                &tja_core::decode(&bytes),
                tja_core::ParseOptions::new(chart_key),
            ) {
                self.skin.set_metadata(song.metadata);
            }
        }
        self.save = Some(store);
    }

    pub fn base_bpm(&self) -> f64 {
        self.base_bpm
    }
    pub fn set_base_bpm(&mut self, bpm: f64) {
        self.base_bpm = bpm;
    }

    pub fn move_cursor(&mut self, delta: i32, now_ms: f64) {
        self.options.update(now_ms);
        if self.options.active() {
            return;
        }
        if !now_ms.is_finite() || now_ms < tja_skin::difficulty::DIFFICULTY_CARD_ENTRY_COMPLETE_MS {
            return;
        }
        if let Some(current) = self.special_course {
            let available = self
                .bars
                .iter()
                .filter(|bar| bar.index >= 5)
                .map(|bar| bar.index)
                .collect::<Vec<_>>();
            if available.len() < 2 {
                return;
            }
            let current = available
                .iter()
                .position(|course| *course == current)
                .unwrap_or(0);
            let next = (current as i32 + delta).rem_euclid(available.len() as i32) as usize;
            self.special_course = Some(available[next]);
            return;
        }
        let from_course = self.current_course();
        let previous = self.cursor;
        if delta > 0 {
            if self.cursor < 5 {
                self.cursor += if self.cursor == 4 && self.show_ura {
                    2
                } else {
                    1
                };
            } else if self.has_course(3) && self.has_course(4) {
                self.show_ura = !self.show_ura;
                self.cursor = if self.show_ura { 6 } else { 5 };
            }
        } else if delta < 0 && self.cursor > 0 {
            self.cursor -= if self.cursor == 6 { 2 } else { 1 };
        }
        if previous == self.cursor {
            return;
        }
        if let (Some(from), Some(to)) = (from_course, self.current_course()) {
            self.skin.play_transition(from, to, now_ms);
        }
        self.skin.start_bar_sway(now_ms);
    }

    /// Action ids stay separate from TJA course ids across JNI.
    pub fn selection(&self) -> i32 {
        self.special_course.unwrap_or(match self.cursor {
            0 => -2,
            1 => -3,
            row => row as i32 - 2,
        })
    }

    pub fn decide(&self) -> Option<i32> {
        let item = self.selection();
        (item < 0 || self.course_level(item) >= 0).then_some(item)
    }

    pub fn begin_decision(&mut self, now_ms: f64) -> Option<i32> {
        self.options.update(now_ms);
        if self.options.active() {
            return None;
        }
        if !now_ms.is_finite() || now_ms < tja_skin::difficulty::DIFFICULTY_CARD_ENTRY_COMPLETE_MS {
            return None;
        }
        let item = self.decide()?;
        if item >= 0 {
            self.skin.begin_menu_decision(now_ms);
        }
        Some(item)
    }

    pub fn set_menu_loop_offset(&mut self, elapsed_ms: f64) {
        self.skin.set_menu_loop_offset(elapsed_ms);
    }

    pub fn restore_play_options(&mut self, encoded: &str) -> bool {
        if self.options.active() {
            return false;
        }
        self.options.restore(encoded)
    }

    pub fn play_options_input(&mut self, command: i32, now_ms: f64) -> bool {
        if command == 6 {
            if now_ms < tja_skin::difficulty::DIFFICULTY_CARD_ENTRY_COMPLETE_MS {
                return false;
            }
            self.options.update(now_ms);
            self.options.open(now_ms)
        } else {
            self.options.input(command, now_ms)
        }
    }

    pub fn play_options_state(&mut self, now_ms: f64) -> String {
        self.options.update(now_ms);
        format!(
            "{};{}",
            i32::from(self.options.active()),
            self.options.encode()
        )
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
        if !self.has_course(course_index) {
            return;
        }
        let previous = self.current_course();
        self.special_course = (course_index >= 5).then_some(course_index);
        if course_index >= 5 {
            return;
        }
        if course_index == 4 {
            self.show_ura = true;
        } else if course_index == 3 {
            self.show_ura = false;
        }
        if let Some(from) = previous {
            self.skin.play_transition(from, course_index, now_ms);
        }
        self.skin.start_bar_sway(now_ms);
        self.cursor = course_index as usize + 2;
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
        self.options.update(transition_elapsed_ms);
        if let Some(course) = self.special_course {
            self.skin
                .draw_special_course(&mut frame, gs, &self.title, &self.subtitle, course);
            self.option_skin
                .draw(&mut frame, gs, &self.options, transition_elapsed_ms);
            return;
        }
        // CActSelect難易度選択画面 L336-360 walks every cell of the current
        // page and gray-tints the ones without a chart.
        let mut page = [DifficultyBar {
            index: 0,
            level: -1,
            clear: 0,
            rank: 0,
        }; 5];
        let page_len = self.visible_page(&mut page);
        let mut items = [DifficultyBar {
            index: -2,
            level: -1,
            clear: 0,
            rank: 0,
        }; 7];
        items[1].index = -1;
        items[2..2 + page_len].copy_from_slice(&page[..page_len]);
        let cursor = match self.cursor {
            0 | 1 => self.cursor,
            _ => page[..page_len]
                .iter()
                .position(|bar| Some(bar.index) == self.current_course())
                .map_or(0, |index| index + 2),
        };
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
            if !self.skin.draw_modern_panel(
                &mut frame,
                gs,
                &self.title,
                &self.subtitle,
                &items[..2 + page_len],
                cursor,
                transition_elapsed_ms,
            ) {
                self.skin.draw_transition_overlay(
                    &mut frame,
                    gs,
                    &self.title,
                    &self.subtitle,
                    &items[..2 + page_len],
                    cursor,
                    transition_elapsed_ms,
                );
            }
            select.render_difficulty_foreground(frame.pixels, width, height, now_ms, cue, course);
        } else {
            self.skin.draw(
                &mut frame,
                gs,
                &self.title,
                &self.subtitle,
                &items[..2 + page_len],
                cursor,
                transition_elapsed_ms,
            );
        }
        self.option_skin
            .draw(&mut frame, gs, &self.options, transition_elapsed_ms);
    }

    fn has_course(&self, index: i32) -> bool {
        self.bars.iter().any(|bar| bar.index == index)
    }

    fn current_course(&self) -> Option<i32> {
        let item = self.selection();
        (item >= 0).then_some(item)
    }

    fn visible_course(&self, index: i32) -> bool {
        match index {
            4 => self.show_ura,
            3 => !self.show_ura,
            index => (0..=2).contains(&index),
        }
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

#[cfg(test)]
mod tests {
    use super::{DifficultyBar, DifficultySession};
    use std::path::Path;

    #[test]
    fn play_options_own_input_until_source_close_counter_finishes() {
        let mut session = DifficultySession::new_with_genre(
            Path::new("__missing_skin__"),
            String::new(),
            String::new(),
            "3\t7",
            "",
        );
        session.move_cursor(1, 2000.0);
        assert_eq!(session.selection(), -3);
        assert!(session.play_options_input(6, 2100.0));
        session.move_cursor(1, 2400.0);
        assert_eq!(session.selection(), -3);
        assert_eq!(session.begin_decision(2400.0), None);
        for _ in 0..8 {
            assert!(session.play_options_input(4, 2400.0));
        }
        assert!(session.play_options_input(1, 2401.0));
        assert_eq!(
            session.play_options_state(2401.0),
            "1;1,0,0,0,2,0,0,0,1,5,0,0,1"
        );
        assert!(session.play_options_input(5, 2402.0));
        assert!(session.play_options_state(2701.0).starts_with("1;"));
        assert!(session.play_options_state(2702.0).starts_with("0;"));
        assert_eq!(session.begin_decision(2703.0), Some(-3));
        assert!(session.play_options_input(6, 2800.0));
        assert_eq!(session.options.values[8], 1);
    }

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
            assert_eq!(session.decide(), Some(-2));
            assert_eq!(session.begin_decision(now_ms), None);
        }
        session.move_cursor(1, 1935.0);
        assert_eq!(session.begin_decision(1935.0), Some(-3));
    }

    #[test]
    fn dan_and_tower_courses_use_a_nonblank_dedicated_stage_and_keep_course_selection() {
        let mut session = DifficultySession::new_with_genre(
            Path::new("__missing_select_skin__"),
            "Course stage".into(),
            "Special course".into(),
            "1\t3\n5\t10\n6\t8",
            "",
        );
        for course in [5, 6] {
            session.select_course(course, 0.0);
            assert_eq!(session.decide(), Some(course));
            let mut pixels = vec![0; 128 * 72];
            session.render(&mut pixels, 128, 72, 2_000.0);
            assert!(pixels.iter().any(|pixel| *pixel != 0));
        }
    }

    #[test]
    fn nijiiro_difficulty_keeps_live_select_character_frames_after_entry_and_resize() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        if !root.is_dir() {
            eprintln!("skip: the jpn-nijiiro asset is not present");
            return;
        }
        let select = std::sync::Arc::new(std::sync::Mutex::new(crate::SelectSession::new(
            &root,
            vec![crate::select_session::SelectEntry {
                metadata: Default::default(),
                title: "Live Select Stage".into(),
                genre: "Namco Original".into(),
                level: 3,
                course_index: 1,
                course: "NORMAL".into(),
                path: "/songs/live.tja".into(),
                audio: None,
                preimage: None,
                subtitle: String::new(),
                levels: [-1, 3, -1, -1, -1],
                bpms: [120; 3],
                rank_ceilings: [0; 5],
                maker: String::new(),
                dan_songs: Vec::new(),
                level_decimal: None,
                dan_tick: 0,
                dan_tick_color: Default::default(),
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
        let changed_background_pixels = (120..600)
            .flat_map(|y| (1200..1280).map(move |x| y * 1280 + x))
            .filter(|index| before[*index] != after[*index])
            .count();
        assert!(
            changed_background_pixels > 50,
            "the Nijiiro backdrop must keep scrolling while choosing a difficulty"
        );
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
    fn source_rows_include_close_options_and_unavailable_courses_without_wrapping() {
        let mut session = DifficultySession::new_with_genre(
            Path::new("__missing_select_skin__"),
            String::new(),
            String::new(),
            "1\t5\n3\t10\n4\t9",
            "",
        );
        assert_eq!(session.begin_decision(2000.0), Some(-2));
        session.move_cursor(-1, 2000.0);
        assert_eq!(session.selection(), -2, "close clamps at the left edge");
        session.move_cursor(1, 2000.0);
        assert_eq!(session.begin_decision(2000.0), Some(-3));
        session.move_cursor(1, 2000.0);
        assert_eq!(session.selection(), 0, "missing Easy remains navigable");
        assert_eq!(session.begin_decision(2000.0), None);
        session.move_cursor(1, 2000.0);
        assert_eq!(session.begin_decision(2000.0), Some(1));
        session.move_cursor(1, 2000.0);
        assert_eq!(session.selection(), 2);
        assert_eq!(session.begin_decision(2000.0), None);
        session.move_cursor(1, 2000.0);
        assert_eq!(session.selection(), 3);
        session.move_cursor(1, 2000.0);
        assert_eq!(session.selection(), 4);
        session.move_cursor(1, 2000.0);
        assert_eq!(session.selection(), 3, "right toggles Ura back to Oni");
        session.move_cursor(1, 2000.0);
        session.move_cursor(-1, 2000.0);
        assert_eq!(session.selection(), 2, "left from Ura selects Hard");
        session.move_cursor(-1, 2000.0);
        session.move_cursor(-1, 2000.0);
        session.move_cursor(-1, 2000.0);
        assert_eq!(session.begin_decision(2000.0), Some(-3));
        session.move_cursor(-1, 2000.0);
        assert_eq!(session.begin_decision(2000.0), Some(-2));
    }

    #[test]
    fn source_rows_stop_at_oni_without_ura_and_enter_ura_only_pages() {
        for (entries, last_course) in [("3\t10", 3), ("4\t9", 4)] {
            let mut session = DifficultySession::new_with_genre(
                Path::new("__missing_select_skin__"),
                String::new(),
                String::new(),
                entries,
                "",
            );
            for _ in 0..8 {
                session.move_cursor(1, 2000.0);
            }
            assert_eq!(session.selection(), last_course);
            session.move_cursor(-1, 2000.0);
            assert_eq!(session.selection(), 2);
        }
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
        assert_eq!(cursor, 0, "course-page fallback is Easy");
        assert_eq!(session.selection(), -2, "actual initial selection is Close");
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
        if !dir.is_dir() {
            eprintln!("skip: the open-taiko asset is not present");
            return;
        }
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
            .record_result(
                "/songs/mada.tja",
                3,
                10,
                1_000_000,
                999,
                0,
                0,
                0,
                true,
                false,
                1_000_000,
            );
        // Normal cleared with misses at 800k: table clear 2, rank 4.
        store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_result(
                "/songs/mada.tja",
                1,
                5,
                800_000,
                50,
                0,
                5,
                0,
                true,
                false,
                1_000_000,
            );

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
