use super::*;

impl ResultSkin {
    pub(crate) fn draw_legacy_dan_rank(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        elapsed_ms: f64,
    ) {
        if let Some(rank) = &self.dan_rank {
            let pass = match result.dan_overall_status {
                Some(tja_core::DanExamStatus::Success) => Some(0),
                Some(tja_core::DanExamStatus::BetterSuccess) => Some(1),
                _ => None,
            };
            // CStage結果.cs:1207-1214 comboType: no 不可 gives 1, and no 良 as well gives 2.
            let combo = match (result.bad == 0, result.perfect == 0) {
                (true, true) => 2,
                (true, false) => 1,
                _ => 0,
            };
            let columns = dan_rank_sheet_columns(rank.width, rank.height);
            let cell = dan_rank_cell(pass, combo);
            let ticks_left = (self.legacy_verdict_end_ms - elapsed_ms).max(0.0);
            if ticks_left <= 270.0 && cell < columns {
                let cell_w = rank.width / columns;
                let alpha = if ticks_left >= 90.0 {
                    ((270.0 - ticks_left) / 180.0).clamp(0.0, 1.0) as f32
                } else {
                    1.0
                };
                let scale = if ticks_left >= 90.0 {
                    1.0 + (((360.0 - ticks_left) / 1.5).to_radians().sin() * 1.4) as f32
                } else {
                    1.0
                };
                // CStage結果.cs:1218,1238 draw the stamp with t2D拡大率考慮中央基準描画 at (130, 380): centred.
                let (x, y) = self.dan_pair("DanResult_Rank", (130.0, 380.0));
                let width = cell_w as f32 * gs * scale;
                let height = rank.height as f32 * gs * scale;
                let rise = if pass.is_none() {
                    ticks_left / 10.0
                } else {
                    0.0
                };
                rank.blit_with_opacity(
                    frame,
                    cell * cell_w,
                    0,
                    cell_w,
                    rank.height,
                    x * gs - width / 2.0,
                    (y - rise as f32) * gs - height / 2.0,
                    width,
                    height,
                    alpha,
                );
            }
        }
    }

    /// CStage結果.cs:1554-1601 (ftDanDisplayExamInfo): the state panel at (0, -4), the score and the
    /// judgement counts at their fixed positions, then the exam rows (DrawExam, isResult) on 総合.
    pub(crate) fn draw_legacy_dan_summary(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
    ) {
        let (state_x, state_y) = self.dan_pair("DanResult_StatePanel", (0.0, -4.0));
        for panel in [&self.dan_state_panel_base, &self.dan_state_panel_main]
            .into_iter()
            .flatten()
        {
            panel.blit(
                frame,
                0,
                0,
                panel.width,
                panel.height,
                state_x * gs,
                state_y * gs,
                panel.width as f32 * gs,
                panel.height as f32 * gs,
            );
        }
        // 0.5.3 hard-codes totalZahyou[0] - (18, 5) = (566, 119); a skin may override it.
        let (score_x, score_y) = self.dan_pair("DanResult_Score", (566.0, 119.0));
        self.draw_result_score(frame, result.score, score_x, score_y, gs);
        // CStage結果.cs:1591: the totals of 良, 可, 不可 and 連打, 最大コンボ, 叩けた数 (width 5).
        let counts = [
            ("DanResult_Perfect", (720.0, 95.0), result.perfect),
            ("DanResult_Good", (720.0, 137.0), result.good),
            ("DanResult_Miss", (720.0, 179.0), result.bad),
            ("DanResult_Roll", (1022.0, 95.0), result.roll_hits),
            ("DanResult_MaxCombo", (1022.0, 137.0), result.max_combo),
            (
                "DanResult_TotalHit",
                (1022.0, 179.0),
                result.perfect + result.good + result.roll_hits,
            ),
        ];
        for (key, default, value) in counts {
            let (x, y) = self.dan_pair(key, default);
            self.draw_result_small_count(frame, value, 5, x, y, gs);
        }
    }

    /// CActResultParameterPanel.t小文字表示 (CStage結果.cs:1591, :1635): "{0,width:####0}", so a field of
    /// `width` cells 22 px apart from x; each digit is a 32x38 cell of Result_Number, centred at (x + 16, y + 19),
    /// so its top-left is (x, y) plus 22 px per cell. A space still takes its cell.
    pub(crate) fn draw_result_small_count(
        &self,
        frame: &mut Frame,
        value: i64,
        width: usize,
        x: f32,
        y: f32,
        gs: f32,
    ) {
        let cell_w = self.number.width / 11;
        let cell_h = self.number.height / 2;
        let text = format!("{value:>width$}");
        for (k, ch) in text.chars().enumerate() {
            let Some(digit) = ch.to_digit(10) else {
                continue;
            };
            self.number.blit(
                frame,
                digit as usize * cell_w,
                0,
                cell_w,
                cell_h,
                (x + 22.0 * k as f32) * gs,
                y * gs,
                cell_w as f32 * gs,
                cell_h as f32 * gs,
            );
        }
    }

    /// CActResultParameterPanel.tスコア文字表示 (CStage結果.cs:1595, 923-940): "{0,7:######0}", each digit a
    /// cell of Result_Score_Number centred at (x - 7 * 33 + 25 + 33 k, y + 30); the score ends at x.
    pub(crate) fn draw_result_score(&self, frame: &mut Frame, value: i64, x: f32, y: f32, gs: f32) {
        let cell_w = (self.score_number.width / 10) as f32;
        let cell_h = self.score_number.height as f32;
        let text = format!("{value:>7}");
        for (k, ch) in text.chars().enumerate() {
            let Some(digit) = ch.to_digit(10) else {
                continue;
            };
            let (left, top) = legacy_score_cell_origin(x, y, k, cell_w, cell_h);
            self.score_number.blit(
                frame,
                digit as usize * cell_w as usize,
                0,
                cell_w as usize,
                cell_h as usize,
                left * gs,
                top * gs,
                cell_w * gs,
                cell_h * gs,
            );
        }
    }

    /// CStage結果.cs ftDanDisplayExamInfo → Dan_Cert.cs DrawExam(isResult: true, offX: 0): the exam rows on
    /// 総合 at the fixed origin (232, 254). The gauge row comes first; the layout has room for six regular
    /// rows, so any beyond that are not drawn (0.5.3 has no page for them either).
    pub(crate) fn draw_skin_dan_conditions(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        rows: &[DanCRow<'_>],
        notes_done: bool,
    ) {
        let regular: Vec<&DanCRow<'_>> = rows
            .iter()
            .filter(|row| row.exam.exam.kind != tja_core::DanExamType::Gauge)
            .collect();
        let page_rows = &regular[..regular.len().min(DAN_C_ROWS_PER_PAGE)];
        let count = page_rows.len();
        let using_dan_font = self.dan_font.is_some();
        let mut font = self.dan_font.take().or_else(|| self.title_font.take());
        let (exam_x, exam_y) = self.dan_pair("DanResult_Exam", (232.0, 254.0));
        for row in rows
            .iter()
            .filter(|row| row.exam.exam.kind == tja_core::DanExamType::Gauge)
        {
            draw_dan_c_row(
                &self.dan_c,
                frame,
                gs,
                row,
                (exam_x, exam_y),
                false,
                notes_done,
                font.as_mut(),
            );
        }
        for (position, row) in page_rows.iter().copied().enumerate() {
            // DrawExam: the bar is the small one from the 4th regular row on, and in a 4, 5 or 6 row set.
            let is_small = position >= 3 || (count > 3 && count % 3 > position) || count == 6;
            let origin = (
                exam_x + if position >= 3 { 503.0 } else { 0.0 },
                exam_y + 101.0 * (position % 3 + 1) as f32,
            );
            draw_dan_c_row(
                &self.dan_c,
                frame,
                gs,
                row,
                origin,
                is_small,
                notes_done,
                font.as_mut(),
            );
        }
        if using_dan_font {
            self.dan_font = font;
        } else {
            self.title_font = font;
        }
    }

    /// A readable app-side result for older skins that ship no 7_DanResult at
    /// all (SimpleStyle). No other skin's art is substituted: the panel is
    /// drawn with the selected skin's own font over its own 6_Result backdrop.
    pub(crate) fn draw_plain_dan_result(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
    ) {
        let background = &self.background;
        background.blit(
            frame,
            0,
            0,
            background.width,
            background.height,
            0.0,
            0.0,
            frame.width as f32,
            frame.height as f32,
        );
        frame.fill_rect(
            0.0,
            0.0,
            frame.width as f32,
            frame.height as f32,
            0xC010_1820,
        );
        let dark_bg = texture_luma(background) < 140.0;
        let (ink, dim) = if dark_bg {
            (0xFFF5_F5F5, 0xFFB8_B8B8)
        } else {
            (0xFF20_2020, 0xFF60_6060)
        };
        let using_dan_font = self.dan_font.is_some();
        let mut font_holder = self.dan_font.take().or_else(|| self.title_font.take());
        let Some(font) = font_holder.as_mut() else {
            return;
        };
        let (status, status_color) = match result.dan_overall_status {
            Some(tja_core::DanExamStatus::BetterSuccess) => ("GOLD PASS", 0xFFFF_D24A),
            Some(tja_core::DanExamStatus::Success) => ("PASS", 0xFFFF_7A6A),
            _ => ("FAILED", 0xFF8A_C8F0),
        };
        font.draw_text(frame, status, 56.0 * gs, 36.0 * gs, 38.0 * gs, status_color);
        font.draw_text(
            frame,
            &format!("SCORE  {}", result.score),
            520.0 * gs,
            44.0 * gs,
            30.0 * gs,
            ink,
        );
        let mut y = 130.0 * gs;
        for (index, song) in result.dan_song_results.iter().enumerate() {
            let line = format!(
                "{}. {}\n   PERFECT {}   GOOD {}   BAD {}   ROLL {}",
                index + 1,
                song.title,
                song.perfect,
                song.good,
                song.bad,
                song.roll_hits
            );
            for (row, text) in line.lines().enumerate() {
                let size = if row == 0 { 28.0 } else { 21.0 } * gs;
                font.draw_text(
                    frame,
                    text,
                    72.0 * gs,
                    y,
                    size,
                    if row == 0 { ink } else { dim },
                );
                y += size * 1.45;
            }
            y += 14.0 * gs;
        }
        y = 130.0 * gs;
        let groups =
            crate::dan_result::grouped_exams(&result.dan_exam_results, result.dan_song_reached);
        for group in groups {
            let exam = &group.exam;
            let name = plain_exam_name(exam.exam.kind);
            let condition = if exam.exam.less {
                format!("< {}", exam.exam.red_value)
            } else {
                format!(">= {}", exam.exam.red_value)
            };
            let (status, color) = match exam.status {
                tja_core::DanExamStatus::BetterSuccess => ("GOLD", 0xFFFF_D24A),
                tja_core::DanExamStatus::Success => ("PASS", 0xFFFF_7A6A),
                tja_core::DanExamStatus::Failure => ("FAIL", 0xFF8A_C8F0),
            };
            font.draw_text(
                frame,
                &format!("{name}  {condition}"),
                980.0 * gs,
                y,
                24.0 * gs,
                ink,
            );
            font.draw_text(
                frame,
                &format!("{}  {status}", exam_value_plain(exam)),
                980.0 * gs,
                y + 30.0 * gs,
                24.0 * gs,
                color,
            );
            if group.songs.len() > 1 {
                let values = group
                    .songs
                    .iter()
                    .map(|value| format!("{value:.0}"))
                    .collect::<Vec<_>>()
                    .join(" / ");
                font.draw_text(frame, &values, 980.0 * gs, y + 60.0 * gs, 21.0 * gs, dim);
                y += 94.0 * gs;
            } else {
                y += 72.0 * gs;
            }
        }
        if using_dan_font {
            self.dan_font = font_holder;
        } else {
            self.title_font = font_holder;
        }
    }

    pub(crate) fn draw_modern_grade_character(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        elapsed_ms: f64,
        title: &str,
        result: &PlayResultTja,
    ) {
        let Some(grade_at) = self.dan_ui.grade_at_ms else {
            return;
        };
        let clock = self.dan_ui.clock(elapsed_ms);
        let Some(modern) = self.modern_dan.as_ref() else {
            return;
        };
        // results_dan starts drawJump after the scroll has settled; the
        // character and nameplate rise from below with an overshoot.
        let Some(offset) =
            modern.grade_jump_offset_at(clock, grade_at, title, self.dan_ui.grade_skip_ms)
        else {
            return;
        };
        if let Some(character) = &mut self.result_character {
            character.draw(
                frame,
                gs,
                clock - grade_at,
                0.0,
                true,
                (740.0, 790.0 + offset),
                440.0,
            );
        }
        modern.draw_grade_nameplate(
            frame,
            gs,
            clock,
            grade_at,
            title,
            result,
            &self.dan_ui,
            self.title_font.as_mut(),
        );
        modern.draw_grade_title_effects(
            frame,
            gs,
            clock,
            grade_at,
            self.dan_ui.grade_skip_ms,
            title,
            result,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_tower_result(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        elapsed_ms: f64,
        tower_type: Option<&str>,
        current_floor: i64,
        total_floors: i64,
    ) {
        frame.fill(0xFF00_0000);
        if let Some(background) = &self.tower_background {
            let max_scroll =
                (background.height as f32 - frame.height as f32 / gs.max(0.001)).max(0.0);
            let scroll = ((elapsed_ms.max(0.0) / 25.0).floor() as f32).min(max_scroll);
            background.blit(
                frame,
                0,
                0,
                background.width,
                background.height,
                0.0,
                -scroll * gs,
                background.width as f32 * gs,
                background.height as f32 * gs,
            );
            let type_index = tower_type
                .and_then(|value| self.tower_names.iter().position(|name| name == value))
                .unwrap_or(0);
            if let Some(tower) = self.tower_art.get(type_index) {
                let y_scale = tower.height as f32 / background.height.max(1) as f32;
                let x = (background.width as f32 - tower.width as f32) / 2.0;
                tower.blit(
                    frame,
                    0,
                    0,
                    tower.width,
                    tower.height,
                    x * gs,
                    -scroll * y_scale * gs,
                    tower.width as f32 * gs,
                    tower.height as f32 * gs,
                );
            }
        }
        if let Some(panel) = &self.tower_panel {
            panel.blit(
                frame,
                0,
                0,
                panel.width,
                panel.height,
                0.0,
                0.0,
                panel.width as f32 * gs,
                panel.height as f32 * gs,
            );
        }

        let ratio = if total_floors > 0 {
            current_floor.max(0) as f64 / total_floors as f64
        } else {
            0.0
        };
        let mut rank = 0usize;
        for condition in [
            ratio >= 0.10,
            ratio >= 0.25,
            ratio >= 0.50,
            ratio >= 0.75,
            ratio >= 1.0 && result.tower_lives_remaining > 0,
            result.bad == 0 && result.mine == 0,
            result.bad == 0 && result.mine == 0 && result.good == 0,
        ] {
            if !condition {
                break;
            }
            rank += 1;
        }
        if let Some(texture) = &self.tower_rank {
            if rank > 0 {
                let cell_w = texture.width / 7;
                let (x, y) = self.pair_value("TowerResult_ScoreRankEffect", (1000.0, 220.0));
                texture.blit(
                    frame,
                    (rank - 1) * cell_w,
                    0,
                    cell_w,
                    texture.height,
                    (x - cell_w as f32 / 2.0) * gs,
                    (y - texture.height as f32 / 2.0) * gs,
                    cell_w as f32 * gs,
                    texture.height as f32 * gs,
                );
            }
        }

        let mut title_font = self.title_font.take();
        if let Some(font) = title_font.as_mut() {
            let labels = [
                (
                    "TowerResult_Toutatsu",
                    "到達階数".to_string(),
                    self.scalar("TowerResult_Font_TowerText48", 48.0),
                    (196.0, 160.0),
                    0xFFFFFFFF,
                    0xFF000000,
                ),
                (
                    "TowerResult_MaxFloors",
                    format!("/{total_floors}階"),
                    self.scalar("TowerResult_Font_TowerText48", 48.0),
                    (616.0, 296.0),
                    0xFF000000,
                    0x00000000,
                ),
                (
                    "TowerResult_Ten",
                    "点".to_string(),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (982.0, 394.0),
                    0xFF000000,
                    0x00000000,
                ),
                (
                    "TowerResult_Score",
                    "スコア".to_string(),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (248.0, 394.0),
                    0xFF000000,
                    0x00000000,
                ),
            ];
            for (key, label, size, (default_x, default_y), fill, outline) in labels {
                let (x, y) = self.pair_value(key, (default_x, default_y));
                let size = size * gs;
                let width = font.measure_text(&label, size);
                if outline != 0 {
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &label,
                        (x + width / (2.0 * gs)) * gs,
                        y * gs,
                        size,
                        fill,
                        outline,
                        gs,
                    );
                } else {
                    font.draw_text(frame, &label, x * gs, y * gs, size, fill);
                }
            }
            for (key, text, size, (default_x, default_y), color) in [
                (
                    "TowerResult_CurrentFloor",
                    current_floor.max(0).to_string(),
                    self.scalar("TowerResult_Font_TowerText72", 72.0),
                    (688.0, 258.0),
                    0xFFFF_A500,
                ),
                (
                    "TowerResult_ScoreCount",
                    result.score.to_string(),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (1026.0, 394.0),
                    0xFF000000,
                ),
                (
                    "TowerResult_RemainingLifes",
                    format!(
                        "{} / {}",
                        result.tower_lives_remaining.max(0),
                        result.tower_lives_max.max(0)
                    ),
                    self.scalar("TowerResult_Font_TowerText", 28.0),
                    (1068.0, 490.0),
                    0xFF000000,
                ),
            ] {
                let (x, y) = self.pair_value(key, (default_x, default_y));
                let size = size * gs;
                let width = font.measure_text(&text, size);
                let (fill, outline) = if key == "TowerResult_CurrentFloor" {
                    (color, 0xFF000000)
                } else {
                    (color, 0x00000000)
                };
                if outline != 0 {
                    numbers::draw_outlined_text(
                        font,
                        frame,
                        &text,
                        (x - width / (2.0 * gs)) * gs,
                        y * gs,
                        size,
                        fill,
                        outline,
                        gs,
                    );
                } else {
                    font.draw_text(frame, &text, (x - width / gs) * gs, y * gs, size, fill);
                }
            }
        }
        self.title_font = title_font;
        if let Some(soul) = &self.tower_soul {
            let (x, y) = self.pair_value("TowerResult_Gauge_Soul", (248.0, 474.0));
            let half_height = (soul.height / 2).max(1);
            soul.blit(
                frame,
                0,
                0,
                soul.width,
                half_height,
                x * gs,
                y * gs,
                soul.width as f32 * gs,
                half_height as f32 * gs,
            );
        }
        self.draw_result_fade(frame, gs, elapsed_ms);
    }

    pub(crate) fn draw_result_fade(&self, frame: &mut Frame, gs: f32, elapsed_ms: f64) {
        let fade = ResultTimeline::new(elapsed_ms, 0.0).fade_alpha();
        if fade <= 0.0 {
            return;
        }
        if let Some(tile) = &self.fade_tile {
            let dw = (tile.width as f32 * gs).max(1.0);
            let dh = (tile.height as f32 * gs).max(1.0);
            for y in (0..frame.height).step_by(dh.ceil() as usize) {
                for x in (0..frame.width).step_by(dw.ceil() as usize) {
                    tile.blit_with_opacity(
                        frame,
                        0,
                        0,
                        tile.width,
                        tile.height,
                        x as f32,
                        y as f32,
                        dw,
                        dh,
                        fade,
                    );
                }
            }
        }
    }

    pub(crate) fn pos(&self, key: &str, player: usize) -> (f32, f32) {
        let x = self
            .values
            .get(&format!("{key}_X"))
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0);
        let y = self
            .values
            .get(&format!("{key}_Y"))
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0);
        (x, y)
    }

    pub(crate) fn pair_value(&self, key: &str, default: (f32, f32)) -> (f32, f32) {
        let mut parts = self
            .values
            .get(key)
            .into_iter()
            .flat_map(|value| value.split(','))
            .filter_map(|value| value.trim().parse::<f32>().ok());
        (
            parts.next().unwrap_or(default.0),
            parts.next().unwrap_or(default.1),
        )
    }

    /// A `DanResultConfig.ini` position, one value per index, with the 0.5.3
    /// default. Keys are `DanResult_<name>_X` / `_Y` (e.g.
    /// `DanResult_SongPanel_Main_X`); a missing key or index keeps the default.
    /// The 0.5 format follows 0.5.3, which has no DanResultConfig.ini reader, so
    /// only the Current (0.7-style) handwritten path reads it.
    pub(crate) fn dan_pos(&self, key: &str, index: usize, default: (f32, f32)) -> (f32, f32) {
        if self.format != crate::config::SkinFormat::Current {
            return default;
        }
        let read = |suffix: &str, fallback: f32| {
            let Some(value) = self.values.get(&format!("{key}_{suffix}")) else {
                return fallback;
            };
            value
                .split(',')
                .nth(index)
                .or_else(|| value.split(',').next())
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(fallback)
        };
        (read("X", default.0), read("Y", default.1))
    }

    /// A single `DanResultConfig.ini` pair (`DanResult_Score=849,178`), read only
    /// on the Current handwritten path like [`Self::dan_pos`].
    pub(crate) fn dan_pair(&self, key: &str, default: (f32, f32)) -> (f32, f32) {
        if self.format != crate::config::SkinFormat::Current {
            return default;
        }
        self.pair_value(key, default)
    }

    pub(crate) fn interval(&self, key: &str) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    pub(crate) fn scalar(&self, key: &str, default: f32) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(default)
    }

    /// Comma list as f32s, skipping unparsable entries (SimpleStyle per-player
    /// arrays like Result_PlateShine_1P_X).
    pub(crate) fn list(&self, key: &str) -> Vec<f32> {
        self.values
            .get(key)
            .map(|value| {
                value
                    .split(',')
                    .filter_map(|item| item.trim().parse::<f32>().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// [`Self::list`] with the SimpleStyle 1080p fallback for skins whose
    /// config omits the key entirely.
    pub(crate) fn shine_list(&self, key: &str, fallback: [f32; 6]) -> Vec<f32> {
        let list = self.list(key);
        if list.is_empty() {
            fallback.to_vec()
        } else {
            list
        }
    }
}
