use super::*;

impl SelectSkin {
    /// OpenTaiko `CActSelect曲リスト.DrawBarCenter`: the settled centre bar is
    /// a 3x3 nine-slice of the bar texture whose middle row/column stretch
    /// with `SongSelect_Bar_Center_Move` so the bar opens around its centre.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_bar_center(
        &self,
        frame: &mut Frame,
        gs: f32,
        texture: &Texture,
        x: f32,
        y: f32,
        move_x: f32,
        move_y: f32,
        tint: Option<u32>,
        draw_overlay: bool,
        full_scale_overlay: bool,
        open_anime: f32,
    ) {
        // Keep the logical thirds fractional so their total spans the full
        // source texture even when its dimensions are not divisible by three.
        let tile_w_f = (texture.width as f32 / 3.0).max(1.0);
        let tile_h_f = (texture.height as f32 / 3.0).max(1.0);
        // The box-open counter (ctBoxOpen) shrinks the bar during folder
        // transitions; outside that window OpenTaiko uses openAnime = 1.
        let texture_xoffset = tile_w_f * (1.0 - open_anime);
        let mid_col_scale_x = (1.0 + (move_x / tile_w_f) * 2.0) * open_anime;
        let mid_row_scale_y = 1.0 + (move_y / tile_h_f) * 2.0;

        // Column baselines with openAnime = 1 (see the C# expressions).
        let col_x = [
            x + texture_xoffset * 1.5 - move_x,
            x + texture_xoffset / 2.0 - move_x + tile_w_f,
            x - texture_xoffset / 2.0 + move_x + tile_w_f * 2.0,
        ];
        let col_scale_x = [open_anime, mid_col_scale_x, open_anime];
        // Row baselines: the middle row stretches both up and down.
        let row_y = [
            y - move_y,
            y + tile_h_f - move_y,
            y + tile_h_f * 2.0 + move_y,
        ];
        let row_scale_y = [1.0, mid_row_scale_y, 1.0];

        for (row, &ry) in row_y.iter().enumerate() {
            for (col, &cx) in col_x.iter().enumerate() {
                let (left, top, w, h) = nine_slice_rect(
                    cx,
                    ry,
                    tile_w_f * col_scale_x[col],
                    tile_h_f * row_scale_y[row],
                    gs,
                );
                let (sx, sw) = thirds_slice(texture.width, col);
                let (sy, sh) = thirds_slice(texture.height, row);
                match tint {
                    Some(tint) => texture.blit_tinted(frame, sx, sy, sw, sh, left, top, w, h, tint),
                    None => texture.blit(frame, sx, sy, sw, sh, left, top, w, h),
                }
            }
        }

        if draw_overlay {
            if let Some(overlay) = &self.bar_genre_overlay {
                let overlay_xoffset = tile_w_f * (1.0 - open_anime);
                // Non-full overlays keep the middle row anchored at y + tile_h
                // and stretch it with (move / tile_h) instead of twice that.
                let (overlay_row_y, overlay_row_scale) = if full_scale_overlay {
                    (
                        [
                            y - move_y,
                            y + tile_h_f - move_y,
                            y + tile_h_f * 2.0 + move_y,
                        ],
                        [1.0, mid_row_scale_y, 1.0],
                    )
                } else {
                    (
                        [y - move_y, y + tile_h_f, y + tile_h_f * 2.0 + move_y],
                        [1.0, 1.0 + (move_y / tile_h_f), 1.0],
                    )
                };
                for (row, &ry) in overlay_row_y.iter().enumerate() {
                    for (col, &cx) in col_x.iter().enumerate() {
                        let (left, top, w, h) = nine_slice_rect(
                            cx + overlay_xoffset,
                            ry,
                            tile_w_f * col_scale_x[col],
                            tile_h_f * overlay_row_scale[row],
                            gs,
                        );
                        let (sx, sw) = thirds_slice(overlay.width, col);
                        let (sy, sh) = thirds_slice(overlay.height, row);
                        overlay.blit(frame, sx, sy, sw, sh, left, top, w, h);
                    }
                }
            }
        }
    }

    /// `CActSelect曲リスト.displayRegularCrowns` (L2849-2913): the song's best
    /// crown and score rank marks, centre-anchored at the skin-space position
    /// `x, y` (the bar position plus `SongSelect_RegularCrowns_Offset`).
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_regular_crowns(
        &self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        x: f32,
        y: f32,
        scale: f32,
        rank_y_adjust: f32,
    ) {
        if song.kind == SongBarKind::Song {
            let course = song.course_index.clamp(0, 4) as usize;
            self.menu_assets.big_level(
                frame,
                song.level,
                course,
                song.metadata.level_icons[course],
                (
                    x - self.regular_crowns_offset.0,
                    y - self.regular_crowns_offset.1,
                ),
                gs,
            );
        }
        if song.favorite {
            self.menu_assets.favorite(
                frame,
                (
                    x - self.regular_crowns_offset.0,
                    y - self.regular_crowns_offset.1,
                ),
                gs,
                scale,
            );
        }
        let (Some(crown), Some(rank)) = (&self.song_select_crown, &self.song_select_score_rank)
        else {
            return;
        };
        // The crown mark rides `ScoreRank_Offset[0]`, the rank mark
        // `ScoreRank_Offset[1]` (L2874, L2881), both centre-based.
        if let Some(best) = regular_mark_course(&song.clears, self.legacy_crown_sheet, true) {
            let (cell, columns) = if self.legacy_crown_sheet {
                // Legacy sheet: Easy..Ura, three successful-clear states each.
                // Assisted/failed is no crown; current tables add one to clear.
                (
                    best * 3 + (song.clears[best] - 2).clamp(0, 2) as usize,
                    15.0,
                )
            } else {
                (crown_cell(song.clears[best]), 4.0)
            };
            let cell_width = crown.width as f32 / columns;
            let (sx, sw) = cell_span(cell as f32 * cell_width, cell_width, crown.width);
            let dw = cell_width * scale * gs;
            let dh = crown.height as f32 * scale * gs;
            if !self.legacy_crown_sheet || song.clears[best] >= 2 {
                crown.blit(
                    frame,
                    sx,
                    0,
                    sw,
                    crown.height,
                    (x + self.crown_mark_offset.0) * gs - dw / 2.0,
                    (y + self.crown_mark_offset.1) * gs - dh / 2.0,
                    dw,
                    dh,
                );
            }
        }
        if let Some(best) = regular_mark_course(&song.ranks, self.legacy_crown_sheet, false) {
            let cell = score_rank_cell(song.ranks[best]);
            let cell_height = rank.height as f32 / 7.0;
            let (sy, sh) = cell_span(cell as f32 * cell_height, cell_height, rank.height);
            let dw = rank.width as f32 * scale * gs;
            let dh = cell_height * scale * gs;
            rank.blit(
                frame,
                0,
                sy,
                rank.width,
                sh,
                (x + self.rank_mark_offset.0) * gs - dw / 2.0,
                (y + self.rank_mark_offset.1 + rank_y_adjust) * gs - dh / 2.0,
                dw,
                dh,
            );
        }
        // Difficulty symbols were added by the current format. Drawing them
        // over the old 15-column crown sheet duplicates its course markings.
        if let Some(symbol) = self
            .dan_difficulty_symbol
            .as_ref()
            .filter(|_| !self.legacy_crown_sheet)
        {
            let cell_width = symbol.width / 5;
            if cell_width > 0 {
                for (index, course) in [
                    best_table_course(&song.clears),
                    best_table_course(&song.ranks),
                ]
                .into_iter()
                .enumerate()
                {
                    if let Some(course) = course {
                        let (offset_x, offset_y) = self.crown_difficulty_offsets[index];
                        symbol.blit(
                            frame,
                            course * cell_width,
                            0,
                            cell_width,
                            symbol.height,
                            (x + offset_x) * gs - cell_width as f32 * gs * 0.25,
                            (y + offset_y) * gs - symbol.height as f32 * gs * 0.25,
                            cell_width as f32 * 0.5 * gs,
                            symbol.height as f32 * 0.5 * gs,
                        );
                    }
                }
            }
        }
    }

    /// The settled centre bar for the selected node kind, matching the
    /// DrawBarCenter call sites in OpenTaiko's score/box/backbox/random blocks.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_center_bar(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        song: &SongBar,
        x: f32,
        y: f32,
        move_x: f32,
        move_y: f32,
        open_anime: f32,
    ) {
        let genre_index = song.genre % self.bar_genres.len().max(1);
        let (texture, tint, overlay, full_scale): (&Texture, Option<u32>, bool, bool) =
            match song.kind {
                SongBarKind::Random => match self.bar_random.as_ref() {
                    Some(texture) => (texture, None, false, false),
                    None => return,
                },
                SongBarKind::BackBox => match self.bar_back.as_ref() {
                    Some(texture) => (texture, None, false, false),
                    None => return,
                },
                SongBarKind::Box => match self.bar_genres.get(genre_index) {
                    Some(texture) => (texture, Some(song.bar_color), true, false),
                    None => return,
                },
                SongBarKind::Song => match self.bar_genres.get(genre_index) {
                    Some(texture) => (texture, Some(song.bar_color), true, true),
                    None => return,
                },
            };
        self.draw_bar_center(
            frame, gs, texture, x, y, move_x, move_y, tint, overlay, full_scale, open_anime,
        );
    }

    /// `CActSelect曲リスト` ctBoxOpen flight offset for one carousel slot:
    /// fly-out (1000..1560), hold at the anim target (1300..1940), fly-in
    /// (1840..2300). Edge slots and the centre never move.
    pub(crate) fn box_slot_offset(&self, slot: usize, value: f64) -> (f32, f32) {
        let count = self.slot_x.len();
        let center = count / 2;
        if count == 0 || slot == 0 || slot == center || slot + 1 >= count {
            return (0.0, 0.0);
        }
        let aim_x = self.bar_anim_x.get(slot).copied().unwrap_or(0.0);
        let aim_y = self.bar_anim_y.get(slot).copied().unwrap_or(0.0);
        if aim_x == 0.0 && aim_y == 0.0 {
            return (0.0, 0.0);
        }
        let value = value as f32;
        let gap = (count.saturating_sub(3)).max(1) as f32;
        let maxfs = center.saturating_sub(1) as f32;
        let movfs = slot.saturating_sub(1) as f32;
        if (1000.0..=1560.0).contains(&value) {
            let curve = 1000.0 + (150.0 / gap) * (maxfs - movfs);
            let rise = (((value - curve) / 4.0 + 90.0).to_radians()).sin();
            (aim_x - rise * aim_x, aim_y - rise * aim_y)
        } else if (1300.0..1940.0).contains(&value) {
            (aim_x, aim_y)
        } else if (1840.0..=2300.0).contains(&value) {
            let curve = 1940.0 - (100.0 / gap) * (maxfs - movfs);
            let fall = (((value - curve) / 4.0).to_radians()).sin();
            (aim_x - fall * aim_x, aim_y - fall * aim_y)
        } else {
            (0.0, 0.0)
        }
    }
}
