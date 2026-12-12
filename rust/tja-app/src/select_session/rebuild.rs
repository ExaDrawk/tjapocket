use super::*;

impl SelectSession {
    pub(super) fn rebuild_visible_items(&mut self) {
        let filtered_view = !self.query.is_empty()
            || self.filter != SelectFilter::All
            || self.difficulty_search.is_some()
            || self.text_search.is_some();
        let query = self.query.to_lowercase();
        let recent_played =
            if self.filter == SelectFilter::Recent || self.sort == SelectSort::RecentDescending {
                self.save.as_ref().map_or_else(HashMap::new, |store| {
                    let store = store.lock().unwrap_or_else(|error| error.into_inner());
                    self.entries
                        .iter()
                        .enumerate()
                        .filter_map(|(index, entry)| {
                            store
                                .course_bests(&entry.path)
                                .and_then(|courses| {
                                    courses
                                        .iter()
                                        .flatten()
                                        .map(|best| best.last_played_ms)
                                        .max()
                                })
                                .filter(|played_at| *played_at > 0)
                                .map(|played_at| (index, played_at))
                        })
                        .collect::<HashMap<_, _>>()
                })
            } else {
                HashMap::new()
            };
        let current_box = self
            .current_folder
            .as_ref()
            .and_then(|path| self.folder_indices.get(path).copied());
        let featured_current = self.current_featured();
        let mut visible = Vec::new();
        // PC's `HideEmptyFolders`: a folder disappears when this view has nothing left in it
        // (e.g. a folder that only holds dan charts). A folder with no charts at all stays —
        // it is Pocket's own container, not a view-emptied one.
        let mut folders_with_any_charts: std::collections::HashSet<PathBuf> =
            std::collections::HashSet::new();
        for entry in &self.entries {
            if let Some(parent) = Path::new(&entry.path).parent() {
                for ancestor in parent.ancestors() {
                    if self.folder_indices.contains_key(ancestor) {
                        folders_with_any_charts.insert(ancestor.to_path_buf());
                    }
                }
            }
        }
        let mut folders_with_charts: std::collections::HashSet<PathBuf> =
            std::collections::HashSet::new();
        for (index, entry) in self.entries.iter().enumerate() {
            let matches_view = match self.filter {
                // song_select_core/Script.lua:564 excludes the 段位道場 / 太鼓タワー genres from the
                // regular list; dan charts (course 5) belong to the dan stage only.
                SelectFilter::All => (0..=4).contains(&entry.course_index),
                SelectFilter::Recent => {
                    (0..=4).contains(&entry.course_index) && recent_played.contains_key(&index)
                }
                SelectFilter::Dan => entry.course_index == 5,
                SelectFilter::Tower => entry.course_index == 6,
            };
            if !matches_view {
                continue;
            }
            let matches_query = query.is_empty()
                || (if let Some(field) = self.text_search {
                    [
                        entry.title.as_str(),
                        entry.subtitle.as_str(),
                        entry.maker.as_str(),
                    ][field]
                        .to_lowercase()
                        .contains(&query)
                } else {
                    [
                        entry.title.as_str(),
                        entry.subtitle.as_str(),
                        entry.genre.as_str(),
                        entry.maker.as_str(),
                        entry.course.as_str(),
                        entry.path.as_str(),
                    ]
                    .into_iter()
                    .any(|value| value.to_lowercase().contains(&query))
                });
            let matches_level = self.difficulty_search.is_none_or(|(course, level)| {
                if course == 3 {
                    entry.levels[3] == level || entry.levels[4] == level
                } else {
                    entry.levels[course] == level
                }
            });
            if !matches_query || !matches_level {
                continue;
            }
            // A featured box holds exactly the songs its uids named (featured.lua's nodes).
            if featured_current.is_some_and(|box_| !self.featured[box_].songs.contains(&index)) {
                continue;
            }
            let Some(parent) = Path::new(&entry.path).parent() else {
                continue;
            };
            // PC's `HideEmptyFolders`: a folder shows while any chart of this view lives in it,
            // whichever level of the tree that chart is at.
            for ancestor in parent.ancestors() {
                if self.folder_indices.contains_key(ancestor) {
                    folders_with_charts.insert(ancestor.to_path_buf());
                }
            }
            if featured_current.is_some()
                || filtered_view
                || nearest_box_index(parent, &self.folder_indices) == current_box
            {
                visible.push((
                    Path::new(&entry.path),
                    SelectNode::Song(index),
                    song_bar(
                        entry,
                        self.inherited_background_type(parent),
                        self.skin.song_text_colors(&entry.genre),
                    ),
                ));
            }
        }
        for (index, folder) in self.folders.iter().enumerate() {
            // A featured box has no sub-folders: its songs are the whole page.
            if filtered_view || featured_current.is_some() {
                break;
            }
            // song_select_core/Script.lua:564 (`SetExcludedGenreFolders`): the regular list hides
            // the dan and tower genre folders.
            if matches!(folder.genre.as_str(), "段位道場" | "太鼓タワー") {
                continue;
            }
            // The search folders are Pocket's own entry points and stay even when empty.
            let emptied_by_view = folders_with_any_charts.contains(&folder.path)
                && !folders_with_charts.contains(&folder.path);
            if emptied_by_view && !matches!(folder.genre.as_str(), "SearchD" | "SearchT") {
                continue;
            }
            let Some(parent) = folder.path.parent() else {
                continue;
            };
            if nearest_box_index(parent, &self.folder_indices) == current_box {
                visible.push((
                    folder.path.as_path(),
                    SelectNode::Box(index),
                    box_bar(
                        folder,
                        self.inherited_background_type(&folder.path),
                        self.skin.song_text_colors(&folder.genre),
                    ),
                ));
            }
        }
        use std::cmp::Reverse;
        match self.sort {
            SelectSort::PathAscending => visible.sort_by_key(|(path, _, _)| *path),
            SelectSort::PathDescending => visible.sort_by_key(|(path, _, _)| Reverse(*path)),
            SelectSort::TitleAscending => {
                visible.sort_by_cached_key(|(path, _, bar)| (bar.title.to_lowercase(), *path))
            }
            SelectSort::TitleDescending => visible
                .sort_by_cached_key(|(path, _, bar)| (Reverse(bar.title.to_lowercase()), *path)),
            SelectSort::SubtitleAscending => {
                visible.sort_by_cached_key(|(path, _, bar)| (bar.subtitle.to_lowercase(), *path))
            }
            SelectSort::SubtitleDescending => visible
                .sort_by_cached_key(|(path, _, bar)| (Reverse(bar.subtitle.to_lowercase()), *path)),
            SelectSort::LevelAscending | SelectSort::LevelDescending => {
                visible.sort_by_cached_key(|(path, _, bar)| {
                    let level = i64::from(bar.level);
                    let level = if self.sort == SelectSort::LevelDescending {
                        -level
                    } else {
                        level
                    };
                    (level, bar.title.to_lowercase(), *path)
                });
            }
            SelectSort::RecentDescending => visible.sort_by_key(|(path, node, _)| {
                let played_at = match node {
                    SelectNode::Song(index) => recent_played.get(index).copied().unwrap_or(0),
                    _ => 0,
                };
                (Reverse(played_at), *path)
            }),
        }
        // featured.lua/sort.lua keep the curated boxes first on the root page, whatever the sort.
        if self.current_folder.is_none() && !filtered_view && !self.featured.is_empty() {
            visible.sort_by_key(|(path, _, _)| {
                match self.featured.iter().position(|box_| box_.path == *path) {
                    Some(order) => (0usize, order),
                    None => (1, 0),
                }
            });
        }
        let candidate_indices = if featured_current.is_some() {
            // No random row inside a curated box (the root's `AppendMainRandomBox` only).
            Vec::new()
        } else if filtered_view {
            visible
                .iter()
                .filter_map(|(_, node, _)| match node {
                    SelectNode::Song(index)
                        if matches!(self.filter, SelectFilter::Dan)
                            && self.entries[*index].course_index == 5
                            || matches!(self.filter, SelectFilter::Tower)
                                && self.entries[*index].course_index == 6
                            || !matches!(self.filter, SelectFilter::Dan | SelectFilter::Tower)
                                && (0..=4).contains(&self.entries[*index].course_index) =>
                    {
                        Some(*index)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        } else {
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(index, entry)| {
                    let chart = Path::new(&entry.path);
                    let inside = self
                        .current_folder
                        .as_ref()
                        .is_none_or(|folder| chart.starts_with(folder));
                    (inside
                        && match self.filter {
                            SelectFilter::Dan => entry.course_index == 5,
                            SelectFilter::Tower => entry.course_index == 6,
                            _ => (0..=4).contains(&entry.course_index),
                        })
                    .then_some(index)
                })
                .collect::<Vec<_>>()
        };
        let item_count = visible.len();
        (self.nodes, self.songs) = visible
            .into_iter()
            .map(|(_, node, bar)| (node, bar))
            .unzip();
        // Stamp OpenTaiko's `tGetSongSelectTableEntry` result onto every song
        // bar so the crown/score-rank marks come from the save file.
        if let Some(store) = self.save.as_ref() {
            let store = store.lock().unwrap_or_else(|e| e.into_inner());
            for (node, song) in self.nodes.iter().zip(self.songs.iter_mut()) {
                let SelectNode::Song(index) = node else {
                    continue;
                };
                let Some(entry) = self.entries.get(*index) else {
                    continue;
                };
                let (clears, ranks) = song_table_state(&store, &entry.path);
                song.favorite = store.is_favorite(&entry.path);
                song.clears = clears;
                song.ranks = ranks;
            }
        }
        if (self.current_folder.is_some() && !filtered_view)
            || self.difficulty_search.is_some()
            || self.text_search.is_some()
        {
            let back_count = if self.skin.list_wrap {
                item_count / 7 + 1
            } else {
                1
            };
            for page in 0..back_count {
                let index = (page * 8).min(self.nodes.len());
                self.nodes.insert(index, SelectNode::BackBox);
                self.songs.insert(index, back_box_bar());
            }
        }
        // standard_dan.lua's list has no random box (`AppendMainRandomBox = false`): every bar is
        // a dan or a folder, so the random row is only added for the regular lists.
        if !candidate_indices.is_empty() && self.filter != SelectFilter::Dan {
            self.nodes.push(SelectNode::Random(candidate_indices));
            self.songs.push(random_bar());
        }
        self.cursor = self.cursor.min(self.nodes.len().saturating_sub(1));
        // The dan list's SideBars art: DANTICK picks the frame, DANTICKCOLOR its tint.
        self.dan.meta = self
            .nodes
            .iter()
            .map(|node| match node {
                SelectNode::Song(index) => self
                    .entries
                    .get(*index)
                    .map_or(tja_skin::select::DanBarMeta::default(), |entry| {
                        tja_skin::select::DanBarMeta::new(entry.dan_tick, entry.dan_tick_color)
                    }),
                _ => tja_skin::select::DanBarMeta::default(),
            })
            .collect();
    }

    pub(super) fn inherited_background_type(&self, directory: &Path) -> usize {
        // OpenTaiko uses CSongListNode.BgType only for an explicit #BGTYPE;
        // HGenreBar falls back to texture "0" for ordinary TJA root entries.
        let mut current = Some(directory);
        while let Some(path) = current {
            if let Some(index) = self.folder_indices.get(path) {
                if let Some(background_type) = self
                    .folders
                    .get(*index)
                    .and_then(|folder| folder.background_type)
                {
                    return background_type;
                }
            }
            current = path.parent();
        }
        CUSTOM_CHARTS_BACKGROUND_TYPE
    }
}
