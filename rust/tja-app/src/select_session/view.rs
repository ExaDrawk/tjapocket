use super::*;

impl SelectSession {
    pub fn selected_detail(&self) -> Option<String> {
        let SelectNode::Song(index) = self.nodes.get(self.cursor)? else {
            return None;
        };
        let entry = self.entries.get(*index)?;
        let mut detail = format!(
            "{}\n{}\n{}\nBPM {}\n{}",
            entry.title, entry.subtitle, entry.genre, entry.bpms[0], entry.maker,
        );
        let labels = ["EASY", "NORMAL", "HARD", "ONI", "URA"];
        for (course, level) in entry.levels.iter().enumerate() {
            if *level >= 0 {
                detail.push_str(&format!("\n{}: Lv{}", labels[course], level));
            }
        }
        if let Some(store) = &self.save {
            let store = store.lock().unwrap_or_else(|error| error.into_inner());
            if let Some(courses) = store.course_bests(&entry.path) {
                for (course, best) in courses.iter().enumerate() {
                    let Some(best) = best else { continue };
                    let clear = match best.clear {
                        tja_library::score_store::CLEAR_PERFECT => "全良",
                        tja_library::score_store::CLEAR_FULL_COMBO => "フルコンボ",
                        tja_library::score_store::CLEAR_CLEARED => "クリア",
                        tja_library::score_store::CLEAR_ASSISTED => "アシスト",
                        _ => "未クリア",
                    };
                    let rank = if best.rank < 0 {
                        "ランク未到達".to_string()
                    } else {
                        format!("ランク{}", best.rank + 1)
                    };
                    detail.push_str(&format!(
                        "\n{}記録: {}点 / {}回 / {} / {}",
                        labels[course], best.score, best.play_count, clear, rank
                    ));
                }
            }
        }
        Some(detail.trim().to_string())
    }

    pub fn view_summary(&self) -> String {
        let filter = match self.filter {
            SelectFilter::All => "すべて",
            SelectFilter::Recent => "最近遊んだ曲",
            SelectFilter::Dan => "段位認定",
            SelectFilter::Tower => "太鼓タワー",
        };
        let sort = match self.sort {
            SelectSort::PathAscending => "パス昇順",
            SelectSort::PathDescending => "パス降順",
            SelectSort::TitleAscending => "曲名昇順",
            SelectSort::TitleDescending => "曲名降順",
            SelectSort::SubtitleAscending => "副題昇順",
            SelectSort::SubtitleDescending => "副題降順",
            SelectSort::LevelAscending => "難易度昇順",
            SelectSort::LevelDescending => "難易度降順",
            SelectSort::RecentDescending => "最近遊んだ順",
        };
        format!(
            "{filter}\t{sort}\t{} / {}",
            self.cursor + 1,
            self.nodes.len()
        )
    }

    pub fn navigation_locked(&self) -> bool {
        self.scroll_animation.is_some() || self.box_animation.is_some()
    }

    pub fn preview_ready(&self) -> bool {
        // CActSelectPresound gates on CStageSongSelect.bCurrentlyScrolling,
        // which only reads ctScrollCounter; ctBarOpen is independent.
        self.scroll_animation.is_none()
    }

    pub fn preview_selection(&mut self) -> Option<Arc<crate::menu_audio::PreviewSelection>> {
        if self.search_context.is_some() {
            return None;
        }
        // RANDOM is not previewed until its chart is actually decided.
        let SelectNode::Song(index) = self.nodes.get(self.cursor)? else {
            return None;
        };
        self.preview_selection_for(*index)
    }

    pub fn decided_preview_selection(
        &mut self,
    ) -> Option<Arc<crate::menu_audio::PreviewSelection>> {
        self.preview_selection_for(self.selected_chart_index()?)
    }

    pub(super) fn preview_selection_for(
        &mut self,
        index: usize,
    ) -> Option<Arc<crate::menu_audio::PreviewSelection>> {
        let entry = self.entries.get(index)?;
        let audio = entry.audio.as_ref()?;
        if let Some(cached) = &self.preview_selection_cache {
            if cached.chart == entry.path && cached.audio == *audio {
                return Some(Arc::clone(cached));
            }
        }
        let selected = Arc::new(crate::menu_audio::PreviewSelection {
            chart: entry.path.clone(),
            audio: audio.clone(),
        });
        self.preview_selection_cache = Some(Arc::clone(&selected));
        Some(selected)
    }

    pub fn menu_character_epoch_ms(&self) -> Option<f64> {
        self.skin.menu_character_epoch_ms()
    }

    pub(super) fn menu_character_cue(
        &self,
        now_ms: f64,
        cue: Option<tja_skin::MenuCharacterCue>,
    ) -> tja_skin::MenuCharacterCue {
        if let Some(cue @ tja_skin::MenuCharacterCue::Jump { .. }) = cue {
            return cue;
        }
        self.bar_flash
            .as_ref()
            .and_then(|flash| flash.started_at_ms)
            .map_or(tja_skin::MenuCharacterCue::Loop, |start| {
                tja_skin::MenuCharacterCue::Select {
                    elapsed_ms: (now_ms - start).max(0.0),
                }
            })
    }

    /// Preserve ctBarFlash's song-decide epoch through asynchronous setup.
    pub fn begin_difficulty(&mut self, now_ms: f64) {
        let flash = self.bar_flash.get_or_insert(BarFlashAnimation {
            started_at_ms: Some(now_ms),
            last_frame_ms: now_ms,
        });
        flash.started_at_ms.get_or_insert(now_ms);
    }

    pub fn resolution(&self) -> (usize, usize) {
        (
            self.skin.resolution.0 as usize,
            self.skin.resolution.1 as usize,
        )
    }

    /// Kind of the carousel node at `cursor` (tests and debug tooling).
    pub fn cursor_kind(&self) -> tja_skin::SongBarKind {
        self.songs
            .get(self.cursor)
            .map(|song| song.kind)
            .unwrap_or(tja_skin::SongBarKind::Song)
    }

    /// Attach the persistent save file; the HUD (including the bar crown and
    /// score rank marks) immediately reflects it.
    pub fn attach_save(&mut self, store: SharedScoreStore) {
        self.save = Some(store);
        self.refresh_hud_counts();
    }

    /// Debug visibility: cached vs live store HUD state.
    pub fn hud_debug(&self) -> String {
        let cached = self.hud_counts[0].medals;
        match &self.save {
            Some(store) => {
                let store = store.lock().unwrap_or_else(|e| e.into_inner());
                format!(
                    "cached={cached} store={} save=1 songs={}",
                    store.medals,
                    store.songs.len()
                )
            }
            None => format!("cached={cached} store=-1 save=0 songs=0"),
        }
    }

    /// Re-read HUD aggregates after a recorded result. The bar crown/score
    /// rank marks read the same save file, so the song list rebuilds with
    /// them (OpenTaiko refills stバー情報 from `tGetSongSelectTableEntry`).
    pub fn refresh_hud_counts(&mut self) {
        if let Some(store) = &self.save {
            {
                let mut store = store.lock().unwrap_or_else(|e| e.into_inner());
                for entry in &self.entries {
                    store.reconcile_rank_ceilings(&entry.path, &entry.rank_ceilings);
                }
                self.hud_counts = std::array::from_fn(|table| store.hud_counts(table));
            }
            self.rebuild_visible_items();
        }
    }

    pub(super) fn selected_high_score(
        &self,
        selected_course: Option<usize>,
    ) -> Option<(usize, i32)> {
        let index = match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => *index,
            _ => return None,
        };
        let path = &self.entries.get(index)?.path;
        let pad = self.skin.hud_table_index(selected_course);
        // The combined Oni/Ura pad uses the chart nearest the Normal anchor.
        // Individual pads, including difficulty selection, read that course
        // even when it has no saved record (CStageSongSelect's HiScore plate).
        let course = if pad == 5 {
            selected_course.filter(|course| *course < 5).unwrap_or(
                tja_skin::select::nearest_score_course(self.songs.get(self.cursor)?),
            )
        } else {
            pad
        };
        let score = self
            .save
            .as_ref()
            .and_then(|store| {
                let store = store.lock().unwrap_or_else(|e| e.into_inner());
                store.course_bests(path)?[course.min(4)]
                    .as_ref()
                    .map(|record| record.score)
            })
            .unwrap_or(0);
        Some((course.min(4), score.min(i32::MAX as i64) as i32))
    }

    /// Chart path of the selected song.
    pub fn search_active(&self) -> bool {
        self.search_context.is_some()
    }
    pub fn cancel_search(&mut self) -> bool {
        if self.search_context.take().is_some() {
            return true;
        }
        if self.difficulty_search.take().is_some() {
            self.rebuild_visible_items();
            return true;
        }
        if self.text_search.take().is_some() {
            self.query.clear();
            self.rebuild_visible_items();
            return true;
        }
        false
    }
}
