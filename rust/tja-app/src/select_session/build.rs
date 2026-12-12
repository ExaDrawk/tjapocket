use super::*;

impl SelectSession {
    pub fn new(skin_dir: &std::path::Path, entries: Vec<SelectEntry>) -> SelectSession {
        Self::new_with_boxes(skin_dir, entries, Vec::new())
    }

    pub fn new_with_boxes(
        skin_dir: &Path,
        entries: Vec<SelectEntry>,
        folders: Vec<tja_library::BoxRecord>,
    ) -> SelectSession {
        let skin = SelectSkin::load(skin_dir).unwrap_or_else(|e| {
            eprintln!("tja-skin select: {e}");
            SelectSkin::empty()
        });
        let folder_indices = folders
            .iter()
            .enumerate()
            .map(|(index, folder)| (folder.path.clone(), index))
            .collect();
        let mut session = SelectSession {
            skin,
            entries,
            preview_selection_cache: None,
            folders,
            folder_indices,
            featured: Vec::new(),
            current_folder: None,
            folder_stack: Vec::new(),
            nodes: Vec::new(),
            songs: Vec::new(),
            cursor: 0,
            search_context: None,
            text_search: None,
            difficulty_search: None,
            query: String::new(),
            filter: SelectFilter::All,
            dan_challenge_choice: None,
            dan: DanState::default(),
            sort: SelectSort::PathAscending,
            scroll_animation: None,
            center_open_animation: Some(CenterOpenAnimation::pending()),
            box_animation: None,
            bar_flash: None,
            score_frame_anime: None,
            random_choice: Cell::new(None),
            save: None,
            hud_counts: [HudCounts::default(); 6],
            play_options: tja_skin::play_options::PlayOptions::new(false),
            play_layout: String::new(),
            debug_scene_ms: None,
            debug_confirm_ms: None,
        };
        session.load_featured_boxes(skin_dir);
        session.rebuild_visible_items();
        session
    }

    /// Reads the skin's `Config/featured_boxes.json` (`featured.lua`'s `M.load`) and turns every box
    /// with at least one song into a virtual folder (`M.insertAll`). The file is the script's
    /// `Config/featured_boxes.json`, i.e. `song_select_core/Config/featured_boxes.json` in the skin.
    pub(super) fn load_featured_boxes(&mut self, skin_dir: &Path) {
        let config =
            skin_dir.join("Modules/Activities/song_select_core/Config/featured_boxes.json");
        let Some(text) = std::fs::read_to_string(&config).ok() else {
            return;
        };
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(text) else {
            return;
        };
        let Some(boxes) = doc.get("boxes").and_then(|value| value.as_array()) else {
            return;
        };
        let wanted: std::collections::HashSet<&str> = boxes
            .iter()
            .flat_map(|box_| {
                box_.get("uids")
                    .and_then(|value| value.as_array())
                    .into_iter()
                    .flatten()
            })
            .filter_map(|uid| uid.as_str())
            .collect();
        // The folder's uniqueID.json id is the song's key (CSongListNode.tGetUniqueId); only the
        // folders whose id a box names are read and kept.
        let mut unique_ids: HashMap<PathBuf, String> = HashMap::new();
        for entry in &self.entries {
            let folder = Path::new(&entry.path).parent().unwrap_or(Path::new(""));
            if unique_ids.contains_key(folder) {
                continue;
            }
            let id =
                read_unique_id(folder).unwrap_or_else(|| folder.to_string_lossy().into_owned());
            if wanted.contains(id.as_str()) {
                unique_ids.insert(folder.to_path_buf(), id);
            }
        }
        for (order, box_) in boxes.iter().enumerate() {
            let uids: Vec<&str> = box_
                .get("uids")
                .and_then(|value| value.as_array())
                .map(|uids| uids.iter().filter_map(|uid| uid.as_str()).collect())
                .unwrap_or_default();
            // featured.lua: GetSongByUniqueId per uid, keeping the config's order.
            let mut songs = Vec::new();
            for uid in uids {
                if let Some(index) = self.entries.iter().position(|entry| {
                    let folder = Path::new(&entry.path).parent().unwrap_or(Path::new(""));
                    unique_ids.get(folder).is_some_and(|id| id == uid)
                }) {
                    if !songs.contains(&index) {
                        songs.push(index);
                    }
                }
            }
            if songs.is_empty() {
                continue;
            }
            let id = box_
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("box");
            let title = box_
                .get("title")
                .and_then(|value| value.as_str())
                .unwrap_or(id)
                .to_string();
            let genre = box_
                .get("genre")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            // A synthetic path under the config file: no chart path starts with it.
            let path = config.join(format!("{order}-{id}"));
            let index = self.folders.len();
            self.folders.push(tja_library::BoxRecord {
                font_color: None,
                box_character: String::new(),
                path: path.clone(),
                title: title.clone(),
                genre: genre.clone(),
                background_type: None,
                background_color: CUSTOM_CHARTS_BACKGROUND_COLOR,
                bar_color: CUSTOM_CHARTS_BAR_COLOR,
            });
            self.folder_indices.insert(path.clone(), index);
            self.featured.push(FeaturedBox { path, songs });
        }
    }

    /// The featured box the list is inside, by its order in the config.
    pub(super) fn current_featured(&self) -> Option<usize> {
        let folder = self.current_folder.as_ref()?;
        self.featured.iter().position(|box_| &box_.path == folder)
    }

    /// Hold the dan stage's animation clock at `ms` since entering the stage
    /// (the host probe's clock: 48 857ms is the PC dan-select reference).
    /// `None` returns to the live audio/monotonic clock.
    pub fn set_debug_scene_ms(&mut self, ms: Option<f64>) {
        self.debug_scene_ms = ms.filter(|value| value.is_finite() && *value >= 0.0);
    }

    /// Hold the dan challenge confirm scroll at `ms` since it opened
    /// (the PC reference frame is 987ms).
    pub fn set_debug_confirm_ms(&mut self, ms: Option<f64>) {
        self.debug_confirm_ms = ms.filter(|value| value.is_finite() && *value >= 0.0);
    }

    pub fn move_cursor(&mut self, delta: i32) {
        if let Some(state) = self.search_context.as_mut() {
            let index = state[2] as usize;
            state[index] = (state[index] + delta).clamp(
                if index == 0 { 0 } else { 1 },
                if index == 0 { 3 } else { 13 },
            );
            return;
        }
        let dan_list = self.filter == SelectFilter::Dan;
        // Script.lua's menu walks the boards in a loop; standard_dan.lua walks the dan list.
        if self.filter == SelectFilter::Dan && self.dan.stage == tja_skin::select::DanStage::Menu {
            // The boards take no input until their flight in has landed, and none at all while
            // they are flying out (Script.lua's `landed` guard and `menu_out` state).
            if delta == 0 || self.dan.menu_out || !self.dan_menu_accepts_choice() {
                return;
            }
            let count = DAN_MENU_ENTRIES as i32;
            let next = (((self.dan.menu_choice as i32 + delta) % count + count) % count) as usize;
            if next != self.dan.menu_choice {
                self.dan.menu_choice = next;
                // Script.lua `selectEntry`: SHARED "Move".
                self.dan.sfx.push(DAN_SFX_MOVE);
            }
            return;
        }
        // The dan list resumes on the very next press (standard_dan.lua `_do_scroll` restarts its
        // own counters), and ignores input until its bars have all appeared.
        if dan_list && !self.dan_list_takes_input() {
            return;
        }
        if self.nodes.is_empty()
            || (!dan_list && (self.scroll_animation.is_some() || self.box_animation.is_some()))
            || delta == 0
        {
            return;
        }
        let previous = self.cursor;
        let previous_dan = if dan_list {
            self.selected_dan_songs().to_vec()
        } else {
            Vec::new()
        };
        let len = self.nodes.len() as i32;
        let next = self.cursor as i32 + delta;
        let next = ((next % len) + len) % len;
        self.cursor = next as usize;
        self.random_choice.set(None);
        if self.cursor != previous && matches!(delta, -1 | 1) && !dan_list {
            self.scroll_animation = Some(ScrollAnimation {
                direction: delta,
                started_at_ms: None,
                last_frame_ms: f64::NEG_INFINITY,
            });
        }
        if self.cursor != previous && dan_list {
            // standard_dan.lua M._do_scroll: the panels and bars slide over their own counters.
            self.dan.scroll = Some(DanScrollState {
                direction: delta,
                started_at_ms: None,
            });
            self.dan.prev_songs = previous_dan;
            self.dan.sfx.push(DAN_SFX_MOVE);
        }
        if self.cursor != previous && !dan_list {
            self.center_open_animation = Some(CenterOpenAnimation::pending());
            // t次に移動/t前に移動 restart ctScoreFrameAnime; its TickLoop only
            // runs again once the centre bar settles.
            self.score_frame_anime = Some(ScoreFrameAnimation {
                started_at_ms: None,
                last_frame_ms: f64::NEG_INFINITY,
            });
        }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The selected node as a stable restore key: `s:<path>\n<course>` for a chart, `b:<path>`
    /// for a folder. Used to put the cursor back when the Activity is recreated.
    pub fn selected_key(&self) -> Option<String> {
        match self.nodes.get(self.cursor)? {
            SelectNode::Song(index) => {
                let entry = self.entries.get(*index)?;
                Some(format!("s:{}\n{}", entry.path, entry.course_index))
            }
            SelectNode::Box(index) => self
                .folders
                .get(*index)
                .map(|folder| format!("b:{}", folder.path.to_string_lossy())),
            SelectNode::BackBox | SelectNode::Random(_) => None,
        }
    }

    /// Put the cursor back on the node [`Self::selected_key`] names. The caller applies the
    /// filter, sort and search first, so the list is the same as when the key was saved.
    pub fn select_key(&mut self, key: &str) -> bool {
        let cursor = if let Some(rest) = key.strip_prefix("s:") {
            let Some((path, course)) = rest.rsplit_once('\n') else {
                return false;
            };
            let Ok(course) = course.parse::<i32>() else {
                return false;
            };
            self.nodes.iter().position(|node| match node {
                SelectNode::Song(index) => self
                    .entries
                    .get(*index)
                    .is_some_and(|entry| entry.path == path && entry.course_index == course),
                _ => false,
            })
        } else if let Some(path) = key.strip_prefix("b:") {
            self.nodes.iter().position(|node| match node {
                SelectNode::Box(index) => self
                    .folders
                    .get(*index)
                    .is_some_and(|folder| folder.path == Path::new(path)),
                _ => false,
            })
        } else {
            None
        };
        let Some(cursor) = cursor else {
            return false;
        };
        if self.cursor != cursor {
            self.cursor = cursor;
            self.random_choice.set(None);
        }
        true
    }
}
