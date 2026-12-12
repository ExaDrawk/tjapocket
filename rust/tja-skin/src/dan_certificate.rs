use super::*;

impl DanCertificateExams {
    pub(crate) fn set_course_dir(&mut self, dir: Option<&std::path::Path>) {
        if !self.legacy_format || self.course_plate_dir.as_deref() == dir {
            return;
        }
        self.course_plate_dir = dir.map(std::path::Path::to_path_buf);
        self.course_plate = dir.and_then(|dir| texture::from_file(&dir.join("Dan_Plate.png")).ok());
    }

    pub(crate) fn load(dir: &std::path::Path, config: &SkinConfig) -> Self {
        let asset = |name: &str| {
            texture::from_file(&dir.join(format!("Graphics/5_Game/17_DanC/{name}.png"))).ok()
        };
        let values = |key: &str, defaults: &[f32]| {
            let parsed: Vec<f32> = config
                .get(key)
                .into_iter()
                .flat_map(|value| value.split(','))
                .filter_map(|part| part.trim().parse().ok())
                .collect();
            if parsed.is_empty() {
                defaults.to_vec()
            } else {
                parsed
            }
        };
        let scalar = |key: &str, default: f32| {
            config
                .get(key)
                .and_then(|value| value.trim().parse().ok())
                .unwrap_or(default)
        };
        Self {
            // CSkin.cs:7294 Game_DanC_Dan_Plate = {149, 416}. Dan_Cert.cs:769-771
            // draws the plate unconditionally, so the default is always drawn.
            plate_position: Some(config_pair_value(
                config,
                "Game_DanC_Dan_Plate",
                (149.0, 416.0),
            )),
            legacy_format: config.format() == crate::config::SkinFormat::OpenTaiko05,
            skin_root: dir.to_path_buf(),
            plate: std::sync::OnceLock::new(),
            course_plate: None,
            course_plate_dir: None,
            base: asset("Base"),
            base_small: asset("Base_Small"),
            mini_base: asset("SmallBase"),
            gauge_base: asset("Gauge_Base"),
            gauges: [
                asset("Gauge_Normal"),
                asset("Gauge_Reach"),
                asset("Gauge_Clear"),
                asset("Gauge_Flush"),
            ],
            rainbow: numbered_texture_frames(&dir.join("Graphics/5_Game/17_DanC/Rainbow"), ""),
            number: asset("Number"),
            small_number: asset("Small_Number"),
            mini_number: asset("MiniNumber"),
            dan_icon: texture::from_file(&dir.join("Graphics/3_DaniSelect/DanIcon.png")).ok(),
            exam_symbol: asset("ExamCymbol"),
            small_exam_symbol: asset("Small_ExamCymbol"),
            exam_type: asset("ExamType"),
            exam_range: asset("ExamRange"),
            failed: asset("Failed"),
            rainbow_timer: scalar("Game_Gauge_Rainbow_Timer", 50.0),
            anim: DanExamAnimation {
                legacy_flash_wrap: config.format() == crate::config::SkinFormat::OpenTaiko05,
                ..DanExamAnimation::default()
            },
            bar_size: config.size2("Game_DanC_Size", (1006, 92)),
            number_size: config.size2("Game_DanC_Number_Size", (48, 58)),
            small_number_size: config.size2("Game_DanC_Small_Number_Size", (24, 29)),
            mini_number_size: config.size2("Game_DanC_MiniNumber_Size", (23, 28)),
            exam_type_size: config.size2("Game_DanC_ExamType_Size", (247, 28)),
            exam_range_size: config.size2("Game_DanC_ExamRange_Size", (54, 30)),
            exam_font_size: scalar("Game_DanC_ExamFont_Size", 14.0),
            song_title_x: values("Game_DanC_Title_X", &DAN_C_TITLE_X_DEFAULT),
            song_title_y: values("Game_DanC_Title_Y", &DAN_C_TITLE_Y_DEFAULT),
            // CSkin.cs:7301 Game_DanC_SubTitle = {806, 277}.
            song_subtitle: config_pair_value(config, "Game_DanC_SubTitle", (806.0, 277.0)),
            song_title_size: scalar("Game_DanC_Title_Size", 30.0),
            song_subtitle_size: scalar("Game_DanC_SubTitle_Size", 22.0),
            // CSkin.cs:7308-7309 Game_DanC_{,SubTitle_}MaxWidth = 710.
            song_title_max_width: scalar("Game_DanC_Title_MaxWidth", 710.0),
            song_subtitle_max_width: scalar("Game_DanC_SubTitle_MaxWidth", 710.0),
            x: values("Game_DanC_X", &[807.0, 70.0, 70.0, 70.0]),
            y: values("Game_DanC_Y", &[116.0, 292.0, 292.0, 292.0]),
            base_offset_x: values("Game_DanC_Base_Offset_X", &[0.0, 503.0]),
            base_offset_y: values("Game_DanC_Base_Offset_Y", &[0.0, 0.0]),
            small_base_offset_x: values("Game_DanC_SmallBase_Offset_X", &[745.0, 410.0]),
            small_base_offset_y: values("Game_DanC_SmallBase_Offset_Y", &[119.0, 119.0]),
            dan_offset: config_pair_value(config, "Game_DanC_Offset", (259.0, 27.0)),
            dan_icon_offset: config_pair_value(config, "Game_DanC_DanIcon_Offset", (44.0, 57.0)),
            dan_icon_mini_offset: config_pair_value(
                config,
                "Game_DanC_DanIcon_Offset_Mini",
                (-19.0, 11.0),
            ),
            dan_icon_title_offset: config_pair_value(
                config,
                "DaniSelect_DanIconTitle_Offset",
                crate::select::DAN_ICON_TITLE_OFFSET_DEFAULT,
            ),
            dan_icon_title_size: scalar(
                "DaniSelect_DanIconTitle_Size",
                crate::select::DAN_ICON_TITLE_SIZE_DEFAULT,
            ),
            dan_icon_colors: config
                .get("DaniSelect_DanIcon_Color")
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(tja_render::ini::parse_hex_color)
                        .collect()
                })
                .unwrap_or_else(open_taiko_dan_icon_colors),
            // CSkin.cs:7284-7285.
            number_offset: config_pair_value(
                config,
                "Game_DanC_Number_Small_Number_Offset",
                (285.0, 38.0),
            ),
            exam_offset: config_pair_value(config, "Game_DanC_Exam_Offset", (222.0, 27.0)),
            padding: scalar("Game_DanC_Padding", 9.0),
            number_padding: scalar("Game_DanC_Number_Padding", 35.0),
            small_number_padding: scalar("Game_DanC_Number_Small_Padding", 41.0),
            exam_range_padding: scalar("Game_DanC_ExamRange_Padding", 49.0),
            number_scale: scalar("Game_DanC_Number_Small_Scale", 0.92),
            exam_number_scale: scalar("Game_DanC_Exam_Number_Scale", 0.47),
        }
    }

    #[allow(clippy::too_many_arguments, clippy::needless_option_as_deref)]
    pub(crate) fn draw(
        &mut self,
        frame: &mut Frame,
        gs: f32,
        resolution: (f32, f32),
        exams: &[tja_core::DanExamResult],
        live: &[tja_core::DanExamLive],
        song_index: usize,
        segment_count: usize,
        elapsed_ms: f64,
        mut font: Option<&mut GlyphFont>,
    ) {
        // Dan_Cert counters: Counter_In closes the curtain (0..999), Counter_Wait
        // shows the closed screen (0..2299), and the exam plate swaps at 800.
        let counter_in = song_index > 0 && elapsed_ms < 1000.0;
        let wait = {
            let value = if song_index == 0 {
                elapsed_ms
            } else {
                elapsed_ms - 1000.0
            };
            (0.0..=2299.0).contains(&value).then_some(value as f32)
        };
        let display_segment = if wait.is_some_and(|value| value < 800.0) {
            song_index.saturating_sub(1)
        } else {
            song_index
        };

        let mut rows: Vec<(
            usize,
            usize,
            &tja_core::DanExamResult,
            Option<&tja_core::DanExamLive>,
        )> = exams
            .iter()
            .enumerate()
            .filter(|(_, exam)| !exam.exam.individual || exam.song_index == display_segment)
            .map(|(index, exam)| (exam.exam.slot.max(0) as usize, index, exam, live.get(index)))
            .collect();
        rows.sort_by_key(|(slot, _, _, _)| *slot);

        let dt = self.anim.advance_clock(elapsed_ms);
        let segment_changed = self.anim.note_segment(song_index);
        let legacy = self.legacy_format;
        if segment_changed {
            // `Dan_Cert.Start(number)` makes the rainbow counters for each segment.
            self.anim
                .start_rainbow(self.rainbow.len(), self.rainbow_timer, legacy);
            // Segment clock origin (chartMs - elapsed_ms) and the counter setup.
            let frames = self.rainbow.len();
            let timer = self.rainbow_timer;
            trace::emit(|| {
                format!(
                    "segment={song_index} segment_start elapsed_ms={elapsed_ms:.3} rainbow_frames={frames} timer={timer:.1} legacy={legacy}"
                )
            });
        }
        for (slot, _, exam, live_row) in &rows {
            let reset_flash = segment_changed && (song_index == 0 || exam.exam.individual);
            self.anim
                .tick_slot(*slot, exam.song_index, exam, *live_row, dt, reset_flash);
        }
        let row_states: Vec<(
            usize,
            usize,
            &tja_core::DanExamResult,
            Option<&tja_core::DanExamLive>,
            DanRowAnimation,
        )> = rows
            .iter()
            .map(|(slot, index, exam, live_row)| {
                let reach = self.anim.reach_for(*slot, exam.song_index);
                let mut row = self.anim.row(*slot, exam, reach, *live_row);
                row.bar_better = if legacy {
                    legacy_bar_better(exam, *live_row)
                } else {
                    row.reach == DanReachStatus::BetterSuccess
                };
                (*slot, *index, *exam, *live_row, row)
            })
            .collect();
        // `Dan_Cert.DrawExam` ticks the rainbow counters on a frame with a rainbow row.
        if row_states.iter().any(|(_, _, _, _, row)| row.bar_better) {
            self.anim.tick_rainbow(elapsed_ms);
        }

        let count = row_states
            .iter()
            .filter(|(_, _, exam, _, _)| exam.exam.kind != tja_core::DanExamType::Gauge)
            .count();
        let mut position = 0usize;
        for (_, index, exam, live_row, row) in &row_states {
            if exam.exam.kind == tja_core::DanExamType::Gauge {
                self.draw_gauge_exam(frame, gs, resolution, exam, row, font.as_deref_mut());
                continue;
            }
            let is_small = position >= 3 || (count > 3 && count % 3 > position) || count == 6;
            let row_opacity = if exam.exam.individual && song_index > 0 {
                match wait {
                    Some(value) if value >= 800.0 => ((value - 800.0) / 255.0).min(1.0),
                    Some(value) if value >= 545.0 => (255.0 - (value - 545.0)) / 255.0,
                    _ => 1.0,
                }
            } else {
                1.0
            };
            self.draw_exam_row(
                frame,
                gs,
                resolution,
                exams,
                live,
                *index,
                exam,
                *live_row,
                row,
                position,
                count,
                is_small,
                row_opacity,
                display_segment,
                song_index,
                segment_count,
                counter_in,
                wait,
                font.as_deref_mut(),
            );
            position += 1;
        }
    }

    /// `Dan_Cert.DrawExam` bar origin for the n-th exam without a gauge.
    pub(crate) fn row_layout(&self, position: usize) -> DanRowLayout {
        let y_index = position % 3 + 1;
        let offset_index = usize::from(position >= 3);
        let origin_x = self.x.get(1).copied().unwrap_or(70.0);
        let origin_y = self.y.get(1).copied().unwrap_or(292.0);
        let bar_x = origin_x + self.base_offset_x.get(offset_index).copied().unwrap_or(0.0);
        let bar_y = origin_y
            + self.base_offset_y.get(offset_index).copied().unwrap_or(0.0)
            + self.bar_size.1 as f32 * y_index as f32
            + y_index as f32 * self.padding;
        DanRowLayout {
            bar_x,
            bar_y,
            lower_y: bar_y + self.bar_size.1 as f32 + self.padding,
        }
    }

    /// One regular (non-gauge) exam row, in `Dan_Cert.DrawExam` order.
    #[allow(clippy::too_many_arguments, clippy::needless_option_as_deref)]
    fn draw_exam_row(
        &self,
        frame: &mut Frame,
        gs: f32,
        resolution: (f32, f32),
        exams: &[tja_core::DanExamResult],
        live: &[tja_core::DanExamLive],
        index: usize,
        exam: &tja_core::DanExamResult,
        live_row: Option<&tja_core::DanExamLive>,
        row_state: &DanRowAnimation,
        position: usize,
        _count: usize,
        is_small: bool,
        row_opacity: f32,
        display_segment: usize,
        song_index: usize,
        segment_count: usize,
        counter_in: bool,
        wait: Option<f32>,
        mut font: Option<&mut GlyphFont>,
    ) {
        let DanRowLayout {
            bar_x,
            bar_y,
            lower_y,
        } = self.row_layout(position);
        let base = if is_small {
            self.base_small.as_ref().or(self.base.as_ref())
        } else {
            self.base.as_ref()
        };
        if let Some(base) = base {
            let cell_h = base.height / 2;
            let cell_w = base.width;
            if cell_h > 0 && cell_w > 0 {
                base.blit(
                    frame,
                    0,
                    if exam.exam.individual { cell_h } else { 0 },
                    cell_w,
                    cell_h,
                    bar_x * gs,
                    bar_y * gs,
                    cell_w as f32 * gs,
                    cell_h as f32 * gs,
                );
            }
        }

        // ExamChange fade windows, shared by the mini bars and the gauge row.
        let fade_in = wait.map_or(0.0, |value| (value - 800.0).max(0.0) / 255.0);
        let fade_out = wait.map_or(1.0, |value| (255.0 - (value - 545.0)) / 255.0);
        if exam.exam.individual {
            self.draw_mini_gauges(
                frame,
                gs,
                resolution,
                exams,
                live,
                index,
                exam,
                is_small,
                bar_x,
                bar_y,
                song_index,
                segment_count,
                counter_in,
                wait,
                fade_in,
                fade_out,
                font.as_deref_mut(),
            );
            // Current song symbol, fading with the plate swap.
            let symbol_opacity = if song_index != 0 {
                match wait {
                    Some(value) if value >= 800.0 => fade_in,
                    Some(value) if value >= 545.0 => fade_out,
                    _ => 1.0,
                }
            } else {
                1.0
            };
            if let Some(symbol) = &self.exam_symbol {
                let sy = display_segment * 41;
                if sy < symbol.height {
                    let h = 41.min(symbol.height - sy);
                    symbol.blit_tinted_with_opacity(
                        frame,
                        0,
                        sy,
                        197.min(symbol.width),
                        h,
                        (bar_x + 5.0) * gs,
                        (lower_y - 64.0) * gs,
                        197.min(symbol.width) as f32 * gs,
                        h as f32 * gs,
                        symbol_opacity,
                        0xFFFF_FFFF,
                    );
                }
            }
        }

        self.draw_gauge_bar(
            frame,
            gs,
            exam,
            live_row,
            row_state,
            is_small,
            bar_x,
            lower_y,
            row_opacity,
        );

        let displayed = dan_displayed_amount(exam, live_row);
        let number_x_scale = self.number_scale * if is_small { 0.6 } else { 1.0 };
        let number_y_scale = self.number_scale * if is_small { 0.8 } else { 1.0 };
        let number_padding = self.number_padding * if is_small { 0.6 } else { 1.0 };
        // Dan_Cert.DrawNumber (Dan_Cert.cs:1236-1248, 0.7): the sheet's second (gold) row is used
        // only for Better_Success, and the grey tint for value 0 or Failure. The 0.5 format keeps
        // its rule (gold unless the value is 0, grey only at 0).
        let (gold, gray) = if self.legacy_format {
            let zero = displayed.round() as i64 == 0;
            (!zero, zero)
        } else {
            (
                row_state.reach == DanReachStatus::BetterSuccess,
                row_state.gray,
            )
        };
        Self::draw_number(
            frame,
            self.number.as_ref(),
            self.number_size,
            displayed.round() as i64,
            (bar_x + self.number_offset.0, lower_y - self.number_offset.1),
            number_padding,
            gold,
            gray,
            number_x_scale,
            number_y_scale + row_state.scale_jump,
            row_opacity,
            gs,
        );

        if exam.exam.individual {
            self.draw_segment_icon(
                frame,
                gs,
                font.as_deref_mut(),
                display_segment + 1,
                (bar_x, bar_y),
                self.dan_icon_offset,
                0.6,
                row_opacity,
            );
        }

        self.draw_condition(
            frame,
            gs,
            resolution,
            lower_y,
            bar_x,
            exam,
            row_state,
            row_opacity,
            is_small,
            font.as_deref_mut(),
        );
    }

    /// `Dan_Cert.DrawExam` mini bars: the previous medley segments' gauges.
    #[allow(clippy::too_many_arguments, clippy::needless_option_as_deref)]
    fn draw_mini_gauges(
        &self,
        frame: &mut Frame,
        gs: f32,
        resolution: (f32, f32),
        exams: &[tja_core::DanExamResult],
        live: &[tja_core::DanExamLive],
        _index: usize,
        exam: &tja_core::DanExamResult,
        is_small: bool,
        bar_x: f32,
        bar_y: f32,
        song_index: usize,
        segment_count: usize,
        counter_in: bool,
        wait: Option<f32>,
        fade_in: f32,
        fade_out: f32,
        mut font: Option<&mut GlyphFont>,
    ) {
        if segment_count < 2 {
            return;
        }
        let small_gap = 33.0 * resolution.1 / 720.0;
        let mini_scale = if is_small { 0.34 } else { 1.0 };
        let mini_gauge_scale = 0.23875 * mini_scale * if is_small { 0.94 } else { 1.0 };
        let mini_padding = (14.0 * resolution.0 / 1280.0).trunc();
        let offset_index = usize::from(is_small);
        let mini_x = bar_x
            + self
                .small_base_offset_x
                .get(offset_index)
                .copied()
                .unwrap_or(0.0);
        let mini_y = bar_y
            + self
                .small_base_offset_y
                .get(offset_index)
                .copied()
                .unwrap_or(0.0);
        for j in 0..segment_count - 1 {
            // A small bar per earlier song, only while `NowShowingNumber` is
            // within two songs of it.
            let mut opacity =
                if (j as i64) > song_index as i64 - 3 && (j as i64) < song_index as i64 {
                    1.0
                } else {
                    0.0
                };
            if j + 1 == song_index {
                // The plate for this song is still swapping in.
                if counter_in || wait.is_some_and(|value| value < 800.0) {
                    opacity = 0.0;
                } else if wait.is_some() {
                    opacity = fade_in;
                }
            } else if j + 3 == song_index {
                // The plate for this song is swapping out.
                if counter_in {
                    opacity = 1.0;
                } else if wait.is_some_and(|value| value < 800.0) {
                    opacity = fade_out;
                }
            }
            if opacity <= 0.0 {
                continue;
            }
            let Some((previous_index, previous)) =
                exams.iter().enumerate().find(|(_, candidate)| {
                    candidate.exam.slot == exam.exam.slot
                        && candidate.song_index == j
                        && candidate.exam.individual
                })
            else {
                continue;
            };
            let previous_live = live.get(previous_index);
            let previous_reach = self.anim.reach_for(exam.exam.slot.max(0) as usize, j);
            let previous_row = previous_reach.gauge_texture_row(previous.exam.less);
            let y = mini_y - (self.bar_size.1 as f32 + self.padding) + (j % 2) as f32 * small_gap;
            if let Some(base) = &self.mini_base {
                base.blit_tinted_with_opacity(
                    frame,
                    0,
                    0,
                    base.width,
                    base.height,
                    mini_x * gs,
                    y * gs,
                    base.width as f32 * mini_scale * gs,
                    base.height as f32 * gs,
                    opacity,
                    0xFFFF_FFFF,
                );
            }
            if let Some(symbol) = &self.small_exam_symbol {
                let sy = j * 28;
                if sy < symbol.height {
                    let h = 28.min(symbol.height - sy);
                    symbol.blit_tinted_with_opacity(
                        frame,
                        0,
                        sy,
                        30.min(symbol.width),
                        h,
                        (mini_x - 30.0) * gs,
                        (y - 3.0) * gs,
                        30.min(symbol.width) as f32 * gs,
                        h as f32 * gs,
                        opacity,
                        0xFFFF_FFFF,
                    );
                }
            }
            let percent = previous_live.map_or_else(
                || {
                    let red = previous.exam.red_value.max(0) as f64;
                    let displayed = dan_displayed_amount(previous, None);
                    if red <= 0.0 || displayed <= 0.0 {
                        0.0
                    } else {
                        ((displayed / red * 100.0) as i64).clamp(1, 100) as f64
                    }
                },
                |live| live.amount_percent(&previous.exam),
            );
            let gauge = if previous_reach == DanReachStatus::BetterSuccess {
                self.rainbow.first()
            } else {
                self.gauges
                    .get(previous_row)
                    .and_then(Option::as_ref)
                    .or_else(|| self.gauges.first().and_then(Option::as_ref))
            };
            if let Some(gauge) = gauge {
                let width = ((percent / 100.0) * gauge.width as f64) as usize;
                if width > 0 {
                    let height = gauge.height as f32 * 0.35185;
                    gauge.blit_tinted_with_opacity(
                        frame,
                        0,
                        0,
                        width,
                        gauge.height,
                        (mini_x + 3.0) * gs,
                        (y + 2.0) * gs,
                        width as f32 * mini_gauge_scale * gs,
                        height * gs,
                        opacity,
                        0xFFFF_FFFF,
                    );
                }
            }
            Self::draw_mini_number(
                frame,
                self.mini_number.as_ref(),
                self.mini_number_size,
                dan_displayed_amount(previous, previous_live).round() as i64,
                (mini_x + 11.0, y + 20.0),
                mini_padding,
                previous_reach == DanReachStatus::BetterSuccess,
                opacity,
                gs,
            );
            self.draw_segment_icon(
                frame,
                gs,
                font.as_deref_mut(),
                j + 1,
                (mini_x, y),
                self.dan_icon_mini_offset,
                0.5,
                opacity,
            );
        }
    }

    /// The large `DanC_Gauge` fill with the white flash and rainbow cross-fade.
    #[allow(clippy::too_many_arguments)]
    fn draw_gauge_bar(
        &self,
        frame: &mut Frame,
        gs: f32,
        exam: &tja_core::DanExamResult,
        live: Option<&tja_core::DanExamLive>,
        row_state: &DanRowAnimation,
        is_small: bool,
        bar_x: f32,
        lower_y: f32,
        row_opacity: f32,
    ) {
        let x_extend = if exam.exam.individual {
            0.663_333_36 * if is_small { 0.215 } else { 1.0 }
        } else if is_small {
            0.32154
        } else {
            1.0
        };
        let percent = live.map_or_else(
            || {
                let red = exam.exam.red_value.max(0) as f64;
                let displayed = dan_displayed_amount(exam, None);
                if red <= 0.0 || displayed <= 0.0 {
                    0.0
                } else {
                    ((displayed / red * 100.0) as i64).clamp(1, 100) as f64
                }
            },
            |live| live.amount_percent(&exam.exam),
        );
        let gauge_x = (bar_x + self.dan_offset.0) * gs;
        let mut draw = |texture: &Texture, opacity: f32| {
            let rail = self
                .gauges
                .first()
                .and_then(Option::as_ref)
                .unwrap_or(texture);
            let height = rail.height as f32;
            let width = ((percent / 100.0) * texture.width as f64) as usize;
            if width == 0 {
                return;
            }
            let y = (lower_y - self.dan_offset.1 - height) * gs;
            texture.blit_tinted_with_opacity(
                frame,
                0,
                0,
                width,
                texture.height,
                gauge_x,
                y,
                width as f32 * x_extend * gs,
                height * gs,
                opacity,
                0xFFFF_FFFF,
            );
            // The flash layer repaints the same cells in white.
            blit_alpha_white(
                frame,
                texture,
                width,
                texture.height,
                gauge_x,
                y,
                width as f32 * x_extend * gs,
                height * gs,
                row_state.white_flash,
            );
        };
        let in_change_window = row_opacity < 1.0;
        if row_state.bar_better && !self.rainbow.is_empty() {
            let index = self.anim.rainbow_index(self.rainbow.len());
            let base = self.anim.rainbow_base(self.rainbow.len());
            if let Some(texture) = self.rainbow.get(index) {
                draw(texture, row_opacity * row_state.gauge_opacity);
            }
            if let Some(texture) = self.rainbow.get(base) {
                let opacity = if in_change_window {
                    row_opacity * row_state.gauge_opacity
                } else {
                    self.anim.rainbow_crossfade()
                };
                draw(texture, opacity);
            }
            return;
        }
        // Dan_Cert.cs:738-746 (0.5.3) picks the gauge texture from the amount
        // percent, not from a reach status: >=100 clear, >70 (or >=70 on a
        // "more" condition) reach, else normal.
        let gauge_row = if self.legacy_format {
            let percent = percent as i32;
            if percent >= 100 {
                2
            } else if (exam.exam.less && percent >= 70) || percent > 70 {
                1
            } else {
                0
            }
        } else {
            row_state.gauge_row
        };
        if let Some(texture) = self
            .gauges
            .get(gauge_row)
            .and_then(Option::as_ref)
            .or_else(|| self.gauges.first().and_then(Option::as_ref))
        {
            draw(texture, row_opacity * row_state.gauge_opacity);
        }
        if row_state.reach == DanReachStatus::Failure && row_state.failed_opacity > 0.0 {
            if let Some(failed) = &self.failed {
                let scale_x = if is_small { 0.33 } else { 1.0 };
                failed.blit_tinted_with_opacity(
                    frame,
                    0,
                    0,
                    failed.width,
                    failed.height,
                    gauge_x,
                    (lower_y - self.dan_offset.1 - failed.height as f32) * gs,
                    failed.width as f32 * scale_x * gs,
                    failed.height as f32 * gs,
                    row_state.failed_opacity,
                    0xFFFF_FFFF,
                );
            }
        }
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_song_title(
        &self,
        frame: &mut Frame,
        gs: f32,
        title: &str,
        subtitle: &str,
        segment_elapsed_ms: f64,
        first_segment: bool,
        font: Option<&mut GlyphFont>,
    ) {
        // Dan_Cert.cs Counter_Text: 0..2899, opened by Counter_Wait (0..2299 on
        // the first song, 1000..3299 after a curtain close) and fading out from
        // 2000 at half speed.
        let Some(opacity) = dan_song_title_opacity(first_segment, segment_elapsed_ms) else {
            return;
        };
        let Some(font) = font else { return };
        let has_subtitle = !subtitle.is_empty();
        let index = usize::from(has_subtitle);
        let title_x = self
            .song_title_x
            .get(index)
            .copied()
            .unwrap_or(DAN_C_TITLE_X_DEFAULT[index]);
        let title_y = self
            .song_title_y
            .get(index)
            .copied()
            .unwrap_or(DAN_C_TITLE_Y_DEFAULT[index]);
        frame.with_opacity(opacity, |frame| {
            // t2DScaledCenterBasedDraw: the final cropped texture is centred
            // both ways at the configured point. CStageSongLoading bakes the
            // line with `CCachedFontRenderer.DrawText`, i.e. the string texture.
            fonts::draw_panel_text_string(
                font,
                frame,
                title,
                (title_x, title_y),
                (0.5, 0.5),
                self.song_title_size,
                self.song_title_max_width,
                (0xFFFF_FFFF, 0xFF00_0000),
                1.0,
                gs,
            );
            if has_subtitle {
                fonts::draw_panel_text_string(
                    font,
                    frame,
                    subtitle,
                    (self.song_subtitle.0, self.song_subtitle.1),
                    (0.5, 0.5),
                    self.song_subtitle_size,
                    self.song_subtitle_max_width,
                    (0xFFFF_FFFF, 0xFF00_0000),
                    1.0,
                    gs,
                );
            }
        });
    }

    fn draw_gauge_exam(
        &self,
        frame: &mut Frame,
        gs: f32,
        resolution: (f32, f32),
        exam: &tja_core::DanExamResult,
        row_state: &DanRowAnimation,
        font: Option<&mut GlyphFont>,
    ) {
        let Some(&origin_x) = self.x.first() else {
            return;
        };
        let origin_y = self.y.first().copied().unwrap_or(116.0);
        let scale = 14.0 * resolution.0 / 1280.0;
        let value = exam.exam.red_value.max(0);
        let mut digits = [0u8; 20];
        let digit_count = decimal_digits(value as u64, &mut digits);
        let exam_padding = (self.small_number_padding * self.exam_number_scale).trunc();
        let x = origin_x - (50.0 - value as f32 / 2.0) * scale + 4.0;
        if let Some(base) = &self.gauge_base {
            base.blit(
                frame,
                0,
                0,
                base.width,
                base.height,
                x * gs,
                origin_y * gs,
                base.width as f32 * gs,
                base.height as f32 * gs,
            );
        }
        if let Some(font) = font {
            // Label: HPrivateFastFont at Game_DanC_ExamFont_Size, white with a
            // saddle-brown edge, centred on the gauge plate. The name is a
            // `TitleTextureKey` (`DrawText`), i.e. the string texture path.
            fonts::draw_panel_text_string(
                font,
                frame,
                "魂ゲージ",
                // Dan_Cert.cs:1156-1161: the label's x has no +4 (that offset is the plate's own).
                (
                    x - 4.0 + 104.0 * resolution.0 / 1280.0,
                    origin_y + 21.0 * resolution.1 / 720.0,
                ),
                (0.5, 0.5),
                self.exam_font_size,
                f32::INFINITY.min(100000.0),
                (0xFFFF_FFFF, 0xFF8B_4513),
                1.0,
                gs,
            );
        }
        Self::draw_number(
            frame,
            self.small_number.as_ref(),
            self.small_number_size,
            value as i64,
            (
                x - 4.0 + 292.0 * resolution.0 / 1280.0 - digit_count as f32 * exam_padding,
                origin_y - self.exam_offset.1 + 64.0 * resolution.0 / 1280.0,
            ),
            exam_padding,
            false,
            // Dan_Cert.cs:1191: the gauge threshold is grey when it is 0 or the stage failed.
            value == 0 || row_state.gray_failure,
            1.0,
            1.0,
            1.0,
            gs,
        );
    }

    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    fn draw_segment_icon(
        &self,
        frame: &mut Frame,
        gs: f32,
        font: Option<&mut GlyphFont>,
        count: usize,
        position: (f32, f32),
        offset: (f32, f32),
        scale: f32,
        opacity: f32,
    ) {
        // v0.5.3 has no DanIcon texture and draws no segment circle during play. Its Dan_Cert.cs
        // only shows the playing song with DanC_ExamCymbol, which draw_exam_row already draws.
        if self.legacy_format {
            return;
        }
        let Some(icon) = self.dan_icon.as_ref() else {
            return;
        };
        if opacity <= 0.0 {
            return;
        }
        let tint = self
            .dan_icon_colors
            .get(count.saturating_sub(1))
            .or_else(|| self.dan_icon_colors.last())
            .copied()
            .unwrap_or(0xFFFF_FFFF);
        let width = icon.width as f32 * scale * gs;
        let height = icon.height as f32 * scale * gs;
        let x = (position.0 + offset.0) * gs;
        let y = (position.1 + offset.1) * gs;
        icon.blit_tinted_with_opacity(
            frame,
            0,
            0,
            icon.width,
            icon.height,
            x - width / 2.0,
            y - height / 2.0,
            width,
            height,
            opacity,
            tint,
        );
        if let Some(font) = font {
            let suffix = match count {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            };
            // DaniSelect_DanIconTitle_Size is drawn at point size *1.3 and
            // centred on the configured offset from the icon centre
            // (`TitleTextureKey`, the string texture path).
            fonts::draw_panel_text_string(
                font,
                frame,
                &format!("{count}{suffix}"),
                (
                    position.0 + offset.0 + self.dan_icon_title_offset.0,
                    position.1 + offset.1 + self.dan_icon_title_offset.1,
                ),
                (0.5, 0.5),
                self.dan_icon_title_size * scale,
                INFINITY_LIMIT,
                (0xFFFF_FFFF, 0xFF00_0000),
                1.0,
                gs,
            );
        }
    }

    #[allow(clippy::needless_option_as_deref)]
    // Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_condition(
        &self,
        frame: &mut Frame,
        gs: f32,
        resolution: (f32, f32),
        lower_y: f32,
        bar_x: f32,
        exam: &tja_core::DanExamResult,
        row_state: &DanRowAnimation,
        row_opacity: f32,
        _is_small: bool,
        mut font: Option<&mut GlyphFont>,
    ) {
        let range_x = bar_x + self.exam_offset.0
            - self
                .exam_range
                .as_ref()
                .map_or(self.exam_range_size.0 as f32, |t| t.width as f32);
        let range_y = lower_y - self.exam_offset.1;
        if let Some(range) = &self.exam_range {
            let cell_h = self.exam_range_size.1 as usize;
            let row = usize::from(exam.exam.less);
            if cell_h > 0 && (row + 1) * cell_h <= range.height {
                range.blit_tinted_with_opacity(
                    frame,
                    0,
                    row * cell_h,
                    (self.exam_range_size.0 as usize).min(range.width),
                    cell_h,
                    range_x * gs,
                    (range_y - cell_h as f32) * gs,
                    self.exam_range_size.0 as f32 * gs,
                    cell_h as f32 * gs,
                    row_opacity,
                    0xFFFF_FFFF,
                );
            }
        }
        let red = exam.exam.red_value.max(0);
        let mut digits = [0u8; 20];
        let digit_count = decimal_digits(red as u64, &mut digits);
        let exam_padding = (self.small_number_padding * self.exam_number_scale).trunc();
        Self::draw_number(
            frame,
            self.small_number.as_ref(),
            self.small_number_size,
            red as i64,
            (
                bar_x + self.exam_offset.0
                    - self.exam_range_padding
                    - digit_count as f32 * exam_padding,
                range_y - 1.0,
            ),
            exam_padding,
            false,
            // Dan_Cert.cs:1144-1150 (0.7): grey at 0 or Failure; 0.5.4 (DrawNumber) only at 0.
            red == 0 || (!self.legacy_format && row_state.reach == DanReachStatus::Failure),
            1.0,
            1.0,
            row_opacity,
            gs,
        );
        let type_width = self.exam_type_size.0 as f32;
        let type_texture_width = self
            .exam_type
            .as_ref()
            .map_or(type_width, |t| t.width as f32);
        let type_x = bar_x + self.exam_offset.0 - type_texture_width + 22.0 * resolution.0 / 1280.0;
        let type_y = lower_y - self.exam_offset.1 - 48.0 * resolution.1 / 720.0;
        if let Some(backdrop) = &self.exam_type {
            let width = (self.exam_type_size.0 as usize).min(backdrop.width);
            let height = (self.exam_type_size.1 as usize).min(backdrop.height);
            backdrop.blit(
                frame,
                0,
                0,
                width,
                height,
                type_x * gs,
                (type_y - height as f32) * gs,
                width as f32 * gs,
                height as f32 * gs,
            );
        }
        if let Some(font) = font.as_deref_mut() {
            let label = dan_exam_label(exam.exam.kind);
            // Dan_Cert.cs:926-928 (0.5.3): the name is centred at the display texture's
            // left edge + 144 and 55 px above the bar's lower edge, i.e. 7 px below the
            // backdrop's centre, not on it (the old centre pushed the top half out).
            let label_x = bar_x + self.exam_offset.0 - type_texture_width + 144.0;
            // 0.7 centres the name on the exam-type backdrop
            // (`_examY - ExamType_Size[1]/2`, Dan_Cert.cs:1152-1166); the 55px
            // offset is the 0.5.3 layout (Dan_Cert.cs 0.5.3:926-928).
            let label_y = if self.legacy_format {
                lower_y - self.exam_offset.1 - 55.0
            } else {
                lower_y
                    - self.exam_offset.1
                    - 48.0 * resolution.1 / 720.0
                    - self.exam_type_size.1 as f32 / 2.0
            };
            // `TitleTextureKey` for the exam name: the string texture path.
            fonts::draw_panel_text_string(
                font,
                frame,
                label,
                (label_x, label_y),
                (0.5, 0.5),
                self.exam_font_size,
                INFINITY_LIMIT,
                (0xFFFF_FFFF, 0xFF8B_4513),
                1.0,
                gs,
            );
        }
    }

    /// One exam number, bottom-centre anchored from the units digit, with the
    /// Timer_Amount pop. `gold` selects the sheet's second row (Better_Success),
    /// `gray` the grey tint (value 0 or Failure, decided by the caller).
    #[allow(clippy::too_many_arguments)]
    fn draw_number(
        frame: &mut Frame,
        texture: Option<&Texture>,
        cell: (u32, u32),
        value: i64,
        anchor: (f32, f32),
        padding: f32,
        gold: bool,
        gray: bool,
        scale_x: f32,
        scale_y: f32,
        opacity: f32,
        gs: f32,
    ) {
        Self::draw_digit_run(
            frame, texture, cell, value, anchor, padding, scale_x, scale_y, gold, gray, opacity, gs,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_mini_number(
        frame: &mut Frame,
        texture: Option<&Texture>,
        cell: (u32, u32),
        value: i64,
        anchor: (f32, f32),
        padding: f32,
        gold: bool,
        opacity: f32,
        gs: f32,
    ) {
        Self::draw_digit_run(
            frame, texture, cell, value, anchor, padding, 1.0, 1.0, gold, false, opacity, gs,
        );
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_digits(
        &self,
        frame: &mut Frame,
        texture: Option<&Texture>,
        cell: (u32, u32),
        value: i64,
        anchor: (f32, f32),
        padding: f32,
        scale_x: f32,
        scale_y: f32,
        gold: bool,
        gray_zero: bool,
        gs: f32,
    ) {
        Self::draw_digit_run(
            frame, texture, cell, value, anchor, padding, scale_x, scale_y, gold, gray_zero, 1.0,
            gs,
        );
    }

    /// OpenTaiko number sheet draw. `DanC_Number`/`DanC_Small_Number` are
    /// addressed as ten cells of the configured size starting one pixel left
    /// of the cell; sheets a pixel or two short (MiniNumber) are clipped, as
    /// the GL sampler does, instead of being dropped.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw_digit_run(
        frame: &mut Frame,
        texture: Option<&Texture>,
        cell: (u32, u32),
        value: i64,
        anchor: (f32, f32),
        padding: f32,
        scale_x: f32,
        scale_y: f32,
        gold: bool,
        gray_zero: bool,
        opacity: f32,
        gs: f32,
    ) {
        let (Some(texture), (cell_w, cell_h)) = (texture, cell) else {
            return;
        };
        let (cell_w, cell_h) = (cell_w as usize, cell_h as usize);
        if cell_w == 0 || cell_h == 0 || value < 0 {
            return;
        }
        let mut digits = [0u8; 20];
        let count = decimal_digits(value as u64, &mut digits);
        let row = usize::from(gold);
        let source_y = row * cell_h;
        if source_y >= texture.height {
            return;
        }
        let source_h = cell_h.min(texture.height - source_y);
        // `gray_zero` is decided by the caller (the grey rule differs per number).
        let tint = if gray_zero { 0xFF80_8080 } else { 0xFFFF_FFFF };
        for (index, digit) in digits[..count].iter().enumerate() {
            let cell_x = cell_w * *digit as usize;
            let source_x = cell_x
                .saturating_sub(1)
                .min(texture.width.saturating_sub(1));
            let source_w = cell_w.min(texture.width - source_x);
            if source_w == 0 {
                continue;
            }
            texture.blit_tinted_with_opacity(
                frame,
                source_x,
                source_y,
                source_w,
                source_h,
                (anchor.0 + index as f32 * padding - cell_w as f32 * scale_x / 2.0) * gs,
                (anchor.1 - source_h as f32 * scale_y) * gs,
                cell_w as f32 * scale_x * gs,
                source_h as f32 * scale_y * gs,
                opacity,
                tint,
            );
        }
    }
}

pub(crate) fn config_pair_value(config: &SkinConfig, key: &str, default: (f32, f32)) -> (f32, f32) {
    let values: Vec<f32> = config
        .get(key)
        .into_iter()
        .flat_map(|value| value.split(','))
        .filter_map(|part| part.trim().parse().ok())
        .collect();
    (
        values.first().copied().unwrap_or(default.0),
        values.get(1).copied().unwrap_or(default.1),
    )
}

/// v0.5.3 `Dan_Cert.DrawExam` (Dan_Cert.cs:593-607): a bar is rainbow when `GetExamStatus` is
/// Better_Success and `GetExamConfirmStatus` holds, i.e. Better for a `More` exam, or Better for a
/// `Less` exam with no notes left (Dan_Cert.cs:1126-1149).
fn legacy_bar_better(exam: &tja_core::DanExamResult, live: Option<&tja_core::DanExamLive>) -> bool {
    // A finished song keeps its final status; a song being played uses the live one.
    let status = live.map_or(exam.status, |live| live.status(&exam.exam));
    status == tja_core::DanExamStatus::BetterSuccess
        && (!exam.exam.less || live.is_none_or(|live| live.notes_remaining <= 0.0))
}

pub(crate) fn dan_exam_label(kind: tja_core::DanExamType) -> &'static str {
    match kind {
        tja_core::DanExamType::Gauge => "魂ゲージ",
        tja_core::DanExamType::Score => "スコア",
        tja_core::DanExamType::Accuracy => "精度",
        tja_core::DanExamType::PercentPerfect => "良率",
        tja_core::DanExamType::Roll => "連打数",
        tja_core::DanExamType::Hit => "叩けた数",
        tja_core::DanExamType::Combo => "コンボ数",
        tja_core::DanExamType::JudgePerfect => "良の数",
        tja_core::DanExamType::JudgeGood => "可の数",
        tja_core::DanExamType::JudgeBad => "不可の数",
        // Lang/ja/lang.json DAN_CONDITION_NAME_ADLIB / DAN_CONDITION_NAME_BOMB.
        tja_core::DanExamType::JudgeAlib => "ADLIBの数",
        tja_core::DanExamType::JudgeMine => "叩けた爆弾",
    }
}
