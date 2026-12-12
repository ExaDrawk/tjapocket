use super::*;

impl SelectSession {
    pub fn decide(&mut self) -> Option<String> {
        // Script.lua's boards take their own decide; the list is not there yet.
        if self.filter == SelectFilter::Dan {
            if self.dan.stage == tja_skin::select::DanStage::Menu {
                return None;
            }
            // standard_dan.lua ignores the list's decide during the bar setup and while the
            // confirm is open.
            if !self.dan_list_takes_input() {
                return None;
            }
        }
        if let Some(mut state) = self.search_context {
            if state[2] == 0 {
                state[2] = 1;
                state[1] = [1, 3, 6, 8][state[0] as usize];
                self.search_context = Some(state);
            } else {
                self.search_context = None;
                self.difficulty_search = Some((state[0] as usize, state[1]));
                self.rebuild_visible_items();
            }
            return None;
        }
        if self.filter != SelectFilter::Dan
            && (self.scroll_animation.is_some() || self.box_animation.is_some())
        {
            return None;
        }
        match self.nodes.get(self.cursor).cloned()? {
            SelectNode::Song(index) => {
                if self.filter == SelectFilter::Dan {
                    // standard_dan.lua `_open_confirm` + SHARED "Decide".
                    self.dan.sfx.push(DAN_SFX_DECIDE);
                }
                self.start_bar_flash();
                self.entries.get(index).map(|entry| entry.path.clone())
            }
            SelectNode::Random(candidates) => {
                self.start_bar_flash();
                self.random_choice_index(&candidates)
                    .and_then(|index| self.entries.get(index).map(|entry| entry.path.clone()))
            }
            SelectNode::Box(index) => {
                if self.folders.get(index)?.genre == "SearchD" {
                    self.search_context = Some([3, 8, 0]);
                    return None;
                }
                let folder = self.folders.get(index)?.path.clone();
                if !self.skin.box_animation_enabled {
                    self.run_box_action(BoxAction::Enter(folder));
                    return None;
                }
                self.start_bar_flash();
                self.box_animation = Some(BoxAnimation {
                    started_at_ms: None,
                    last_frame_ms: f64::NEG_INFINITY,
                    value: 200.0,
                    action: BoxAction::Enter(folder),
                    swapped: false,
                });
                None
            }
            SelectNode::BackBox => {
                if self.difficulty_search.take().is_some() {
                    self.rebuild_visible_items();
                    return None;
                }
                if self.text_search.take().is_some() {
                    self.query.clear();
                    self.rebuild_visible_items();
                    return None;
                }
                if !self.skin.box_animation_enabled {
                    self.run_box_action(BoxAction::Exit);
                    return None;
                }
                self.start_bar_flash();
                self.box_animation = Some(BoxAnimation {
                    started_at_ms: None,
                    last_frame_ms: f64::NEG_INFINITY,
                    value: 200.0,
                    action: BoxAction::Exit,
                    swapped: false,
                });
                None
            }
        }
    }

    /// `CStageSongSelect` starts `ctBarFlash` on every song decide and folder
    /// open/close (`Start(0, 2700, SongSelect_Box_Opening_Interval)`).
    pub(super) fn start_bar_flash(&mut self) {
        self.bar_flash = Some(BarFlashAnimation {
            started_at_ms: None,
            last_frame_ms: f64::NEG_INFINITY,
        });
    }

    pub(super) fn run_box_action(&mut self, action: BoxAction) {
        match action {
            BoxAction::Enter(folder) => {
                self.folder_stack.push(FolderState {
                    folder: self.current_folder.take(),
                    nodes: mem::take(&mut self.nodes),
                    songs: mem::take(&mut self.songs),
                    cursor: self.cursor,
                });
                self.current_folder = Some(folder);
                self.cursor = 0;
                self.scroll_animation = None;
                self.center_open_animation = Some(CenterOpenAnimation::pending());
                // tUpdateCurSong stops ctScoreFrameAnime on the folder swap.
                self.score_frame_anime = None;
                self.random_choice.set(None);
                self.rebuild_visible_items();
            }
            BoxAction::Exit => {
                if let Some(previous) = self.folder_stack.pop() {
                    self.current_folder = previous.folder;
                    self.nodes = previous.nodes;
                    self.songs = previous.songs;
                    self.cursor = previous.cursor.min(self.nodes.len().saturating_sub(1));
                    self.scroll_animation = None;
                    self.center_open_animation = Some(CenterOpenAnimation::pending());
                    self.score_frame_anime = None;
                    self.random_choice.set(None);
                }
            }
        }
    }

    /// Advance OpenTaiko's `ctBoxOpen` (200..2700, 1.3ms per tick with a
    /// 0.65ms window while the bars hold off-screen). `None` when idle.
    pub(super) fn box_animation_progress(&mut self, now_ms: f64) -> Option<BoxTransition> {
        {
            let animation = self.box_animation.as_mut()?;
            let now_ms = if now_ms.is_finite() {
                now_ms.max(animation.last_frame_ms)
            } else {
                animation.started_at_ms.unwrap_or(0.0)
            };
            animation.last_frame_ms = now_ms;
            let started = *animation.started_at_ms.get_or_insert(now_ms);
            animation.value = BoxTransition::value_at_interval(
                now_ms - started,
                self.skin.box_opening_interval(),
            );
        }
        if self.box_animation.as_ref()?.value >= BoxTransition::SWAP_VALUE {
            let animation = self.box_animation.as_mut().unwrap();
            if !animation.swapped {
                animation.swapped = true;
                let action = mem::replace(&mut animation.action, BoxAction::Exit);
                self.run_box_action(action);
            }
        }
        let animation = self.box_animation.as_mut()?;
        if animation.value >= BoxTransition::END_VALUE {
            self.box_animation = None;
            return None;
        }
        Some(BoxTransition {
            motion: BoxMotion::Open,
            value: animation.value,
        })
    }

    pub fn decide_audio(&self) -> Option<String> {
        self.selected_chart_index()
            .and_then(|index| self.entries.get(index)?.audio.clone())
    }

    pub fn decide_course(&self) -> Option<i32> {
        self.selected_chart_index()
            .and_then(|index| self.entries.get(index).map(|entry| entry.course_index))
    }

    pub(super) fn selected_chart_index(&self) -> Option<usize> {
        match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => self.entries.get(*index).map(|_| *index),
            SelectNode::Random(candidates) => self.random_choice_index(candidates),
            SelectNode::Box(_) | SelectNode::BackBox => None,
        }
    }

    pub(super) fn random_choice_index(&self, candidates: &[usize]) -> Option<usize> {
        if candidates.is_empty() {
            return None;
        }
        Some(self.random_choice.get().unwrap_or_else(|| {
            let ticks = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let index = candidates[(ticks % candidates.len() as u128) as usize];
            self.random_choice.set(Some(index));
            index
        }))
    }

    pub(super) fn selected_node_path(&self) -> Option<PathBuf> {
        match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => self
                .entries
                .get(*index)
                .map(|entry| PathBuf::from(&entry.path)),
            SelectNode::Box(index) => self.folders.get(*index).map(|folder| folder.path.clone()),
            SelectNode::BackBox | SelectNode::Random(_) => None,
        }
    }

    pub(super) fn rebuild_preserving_selection(&mut self) {
        let selected = self.selected_node_path();
        let selected_course = self
            .selected_chart_index()
            .and_then(|index| self.entries.get(index))
            .map(|entry| entry.course_index);
        self.rebuild_visible_items();
        if let Some(path) = selected {
            if let Some(cursor) = self.nodes.iter().position(|node| match node {
                SelectNode::Song(index) => self.entries.get(*index).is_some_and(|entry| {
                    Path::new(&entry.path) == path && Some(entry.course_index) == selected_course
                }),
                SelectNode::Box(index) => self
                    .folders
                    .get(*index)
                    .is_some_and(|folder| folder.path == path),
                SelectNode::BackBox | SelectNode::Random(_) => false,
            }) {
                self.cursor = cursor;
            }
        }
    }
}
