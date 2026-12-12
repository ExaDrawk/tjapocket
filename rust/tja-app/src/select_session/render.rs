use super::*;

impl SelectSession {
    pub fn render(&mut self, pixels: &mut [u32], width: usize, height: usize, now_ms: f64) {
        self.render_impl(pixels, width, height, now_ms, None);
    }

    /// Continue the very same song-select stage behind difficulty selection.
    /// The background/menu epochs stay absolute; only ctDifficultyIn is relative.
    // Many parameters: the flat (pixels, size, now) shape matches the JNI render entry points.
    #[allow(clippy::too_many_arguments)]
    pub fn render_difficulty_underlay(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
        counter: f64,
        cue: tja_skin::MenuCharacterCue,
        course: usize,
    ) {
        self.render_impl(pixels, width, height, now_ms, Some((counter, cue, course)));
    }

    /// Legacy stage foreground runs after the difficulty actor, using the
    /// same retained character textures and absolute loop epoch.
    // Many parameters: the flat (pixels, size, now) shape matches the JNI render entry points.
    #[allow(clippy::too_many_arguments)]
    pub fn render_difficulty_foreground(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
        cue: tja_skin::MenuCharacterCue,
        course: usize,
    ) {
        if !self.skin.legacy_foreground_on_top() {
            return;
        }
        let gs =
            (width as f32 / self.skin.resolution.0).min(height as f32 / self.skin.resolution.1);
        let selected_score = self.selected_high_score(Some(course));
        let cue = self.menu_character_cue(now_ms, Some(cue));
        self.skin.draw_foreground(
            &mut tja_render::Frame::new(pixels, width, height),
            gs,
            now_ms,
            cue,
            course,
            selected_score,
            true,
        );
    }

    pub(super) fn render_impl(
        &mut self,
        pixels: &mut [u32],
        width: usize,
        height: usize,
        now_ms: f64,
        difficulty: Option<(f64, tja_skin::MenuCharacterCue, usize)>,
    ) {
        // Aspect-fit the 1920x1080 skin space into the buffer.
        let gs =
            (width as f32 / self.skin.resolution.0).min(height as f32 / self.skin.resolution.1);
        let mut frame = tja_render::Frame::new(pixels, width, height);
        let scroll = self.scroll_animation_progress(now_ms);
        let center_open = self.center_open_progress(now_ms);
        let box_transition = self.box_animation_progress(now_ms);
        let bar_flash = self.bar_flash_progress(now_ms);
        let score_frame_anime = self.score_frame_progress(now_ms);
        let menu_character = self.menu_character_cue(now_ms, difficulty.map(|state| state.1));
        let table = self.skin.hud_table_index(difficulty.map(|state| state.2));
        let counts = self.hud_counts[table];
        self.skin.set_hud_stats(SelectionHudStats {
            score_rank_counts: counts.score_rank_counts,
            crown_counts: counts.crown_counts,
            medals: counts.medals.min(i32::MAX as i64) as i32,
        });
        self.skin
            .set_selected_high_score(self.selected_high_score(difficulty.map(|state| state.2)));
        let selected_preimage = match self.nodes.get(self.cursor) {
            Some(SelectNode::Song(index)) => self
                .entries
                .get(*index)
                .and_then(|entry| entry.preimage.as_deref())
                .map(Path::new),
            _ => None,
        };
        let selected_dan_songs = match self.nodes.get(self.cursor) {
            Some(SelectNode::Song(index)) => self
                .entries
                .get(*index)
                .map(|entry| entry.dan_songs.as_slice())
                .unwrap_or_default(),
            _ => &[],
        };
        if self.filter == SelectFilter::Dan {
            frame.fill(0xFF10_1010);
            let open_ms = self.skin.dan_confirm_open_ms();
            let close_ms = self.skin.dan_confirm_close_ms();
            let slide_ms = self.skin.dan_list_slide_ms();
            let out_done_ms = self.skin.dan_menu_out_done_ms();
            let (anim, confirm) = self.dan_views(now_ms, open_ms, close_ms, slide_ms, out_done_ms);
            if self.filter != SelectFilter::Dan {
                // The Pagoda board handed over to the tower select on this frame.
                let dan_songs = dan_songs_of(&self.nodes, &self.entries, self.cursor);
                self.skin.draw_special_stage(
                    &mut frame,
                    gs,
                    &self.songs,
                    self.cursor,
                    tja_skin::SpecialSelectMode::Tower,
                    now_ms,
                    self.dan_challenge_choice,
                    dan_songs,
                    &[],
                );
                return;
            }
            let dan_songs = dan_songs_of(&self.nodes, &self.entries, self.cursor);
            let best = self.selected_dan_best();
            let course_dir = match self.nodes.get(self.cursor) {
                Some(SelectNode::Song(index)) => self.entries.get(*index).and_then(|entry| {
                    std::path::Path::new(&entry.path)
                        .parent()
                        .map(std::path::Path::to_path_buf)
                }),
                _ => None,
            };
            self.skin.set_dan_course_dir(course_dir.as_deref());
            let drawn = self.skin.draw_dan_stage(
                &mut frame,
                gs,
                &self.songs,
                self.cursor,
                dan_songs,
                &self.dan.prev_songs,
                &self.dan.meta,
                best.as_ref(),
                anim,
                confirm,
            );
            if !drawn {
                self.skin.draw_special_stage(
                    &mut frame,
                    gs,
                    &self.songs,
                    self.cursor,
                    tja_skin::SpecialSelectMode::Dan,
                    now_ms,
                    self.dan_challenge_choice,
                    dan_songs,
                    &self.dan.meta,
                );
            }
            return;
        }
        if self.filter == SelectFilter::Tower {
            frame.fill(0xFF10_1010);
            let dan_songs = dan_songs_of(&self.nodes, &self.entries, self.cursor);
            self.skin.draw_special_stage(
                &mut frame,
                gs,
                &self.songs,
                self.cursor,
                tja_skin::SpecialSelectMode::Tower,
                now_ms,
                self.dan_challenge_choice,
                dan_songs,
                &[],
            );
            return;
        }
        self.skin.draw_animated_with_preimage(
            &mut frame,
            gs,
            &self.songs,
            self.cursor,
            now_ms,
            SelectAnimation {
                omit_foreground: difficulty.is_some() && self.skin.legacy_foreground_on_top(),
                difficulty_counter: difficulty.map(|state| state.0),
                selected_course: difficulty.map(|state| state.2),
                menu_character,
                scroll,
                center_open,
                box_transition,
                bar_flash,
                score_frame_anime,
            },
            selected_preimage,
            selected_dan_songs,
        );
        if let Some(state) = self.search_context {
            self.skin.draw_difficulty_search(&mut frame, gs, state);
        }
    }

    pub(super) fn scroll_animation_progress(&mut self, now_ms: f64) -> Option<SongScroll> {
        let duration_ms = self.skin.scroll_duration_ms();
        let animation = self.scroll_animation.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let elapsed_ms = (now_ms - started_at_ms).max(0.0);
        if elapsed_ms >= duration_ms {
            self.scroll_animation = None;
            return None;
        }
        let eased = (elapsed_ms / duration_ms * std::f64::consts::FRAC_PI_2).sin() as f32;
        Some(SongScroll {
            direction: animation.direction,
            progress: eased,
        })
    }

    pub(super) fn center_open_progress(&mut self, now_ms: f64) -> Option<SongBarOpen> {
        let animation = self.center_open_animation.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let elapsed_ms = (now_ms - started_at_ms).max(0.0);
        let counter = (elapsed_ms / 2.0).floor().min(260.0) as u16;
        if counter >= 260 {
            self.center_open_animation = None;
            return None;
        }
        Some(SongBarOpen { counter })
    }

    /// Advance `ctBarFlash` (0..2700, 1ms per tick); `None` once it ends, like
    /// the C# counter's `IsEnded`.
    pub(super) fn bar_flash_progress(&mut self, now_ms: f64) -> Option<BarFlash> {
        let animation = self.bar_flash.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let counter = ((now_ms - started_at_ms).max(0.0)).floor().min(2700.0) as u16;
        if counter >= BarFlash::END_VALUE {
            self.bar_flash = None;
            return None;
        }
        Some(BarFlash { counter })
    }

    /// Advance `ctScoreFrameAnime` (0..6000 TickLoop). The C# draw loop only
    /// ticks it while `BarAnimeCount == 1.0`, so the loop freezes whenever the
    /// centre bar is still settling.
    pub(super) fn score_frame_progress(&mut self, now_ms: f64) -> Option<u16> {
        if self.center_open_animation.is_some() {
            return None;
        }
        let animation = self.score_frame_anime.as_mut()?;
        let now_ms = if now_ms.is_finite() {
            now_ms.max(animation.last_frame_ms)
        } else {
            animation.started_at_ms.unwrap_or(0.0)
        };
        animation.last_frame_ms = now_ms;
        let started_at_ms = *animation.started_at_ms.get_or_insert(now_ms);
        let elapsed_ms = (now_ms - started_at_ms).max(0.0);
        Some((elapsed_ms.floor() as i64).rem_euclid(6000) as u16)
    }
}
