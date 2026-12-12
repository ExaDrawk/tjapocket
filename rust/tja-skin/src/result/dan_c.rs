use super::*;

impl DanCArt {
    pub(crate) fn load(dir: &std::path::Path, config: &SkinConfig) -> Self {
        let sheet = |name: &str| {
            texture::from_file(&dir.join(format!("Graphics/5_Game/17_DanC/{name}"))).ok()
        };
        Self {
            base: sheet("Base.png"),
            base_small: sheet("Base_Small.png"),
            gauge: ["Normal", "Reach", "Clear", "Flush"]
                .iter()
                .map(|kind| sheet(&format!("Gauge_{kind}.png")))
                .collect(),
            rainbow: sheet("Rainbow/0.png"),
            failed: sheet("Failed.png"),
            number: sheet("Number.png"),
            number_cell: config.size2("Game_DanC_Number_Size", (48, 58)),
            small_number: sheet("Small_Number.png"),
            small_number_cell: config.size2("Game_DanC_Small_Number_Size", (24, 29)),
            exam_range: sheet("ExamRange.png"),
            exam_range_cell: config.size2("Game_DanC_ExamRange_Size", (54, 30)),
            exam_type: sheet("ExamType.png"),
            exam_type_size: config.size2("Game_DanC_ExamType_Size", (247, 28)),
            exam_cymbol: sheet("ExamCymbol.png"),
            small_cymbol: sheet("Small_ExamCymbol.png"),
            small_base: sheet("SmallBase.png"),
            mini_number: sheet("MiniNumber.png"),
            mini_number_cell: config.size2("Game_DanC_MiniNumber_Size", (23, 28)),
        }
    }
}

/// Dan_Cert.cs GetAmountToPercent: the share of the target reached (以上) or still to go (未満).
pub(crate) fn dan_c_percent(exam: &tja_core::DanExamResult) -> f64 {
    let red = exam.exam.red_value as f64;
    if red <= 0.0 {
        return 0.0;
    }
    let share = if exam.exam.less {
        (red - exam.value) / red
    } else {
        exam.value / red
    };
    (share * 100.0).clamp(0.0, 100.0)
}

/// Dan_Cert.cs LdrawGaugeTypetwo: the gauge's type (Normal 0, Reach 1, Clear 2) from its share.
pub(crate) fn dan_c_gauge_type(exam: &tja_core::DanExamResult, percent: f64) -> usize {
    if percent >= 100.0 {
        2
    } else if (!exam.exam.less && percent >= 70.0) || percent > 70.0 {
        1
    } else {
        0
    }
}

/// One DrawExam row (isResult), in Dan_Cert.cs order: base, the earlier songs' mini bars, the song icon,
/// the gauge, the current value, the threshold, 以上/未満, the type strip and name, then the failed stamp.
/// `origin` is the bar origin and `is_small` the half-width bar. `notes_done` is whether the notes are all
/// judged (notesremain <= 0), which the gauge's reach check needs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_dan_c_row(
    art: &DanCArt,
    frame: &mut Frame,
    gs: f32,
    row: &DanCRow<'_>,
    origin: (f32, f32),
    is_small: bool,
    notes_done: bool,
    font: Option<&mut GlyphFont>,
) {
    let exam = row.exam;
    let (bar_x, bar_y) = origin;
    // Dan_Cert.cs: lowerBarYOffset = barYOffset + Game_DanC_Size[1] + Game_DanC_Padding (92 + 9).
    let lower = bar_y + 92.0 + 9.0;
    let small: f32 = if is_small { 0.6 } else { 1.0 };
    let confirmed = exam.status == tja_core::DanExamStatus::BetterSuccess;

    let base = if is_small {
        art.base_small.as_ref()
    } else {
        art.base.as_ref()
    };
    if let Some(base) = base {
        let cell_h = base.height / 2;
        if cell_h > 0 {
            base.blit(
                frame,
                0,
                if exam.exam.individual { cell_h } else { 0 },
                base.width,
                cell_h,
                bar_x * gs,
                bar_y * gs,
                base.width as f32 * gs,
                cell_h as f32 * gs,
            );
        }
    }

    // The earlier songs (DrawExam: miniBarPositionX = barX + 745, or 410 when small; Y = barY + 119 + 33 i - 101).
    let base_scale = if is_small { 0.34 } else { 1.0 };
    for (index, earlier) in row.earlier.iter().enumerate() {
        let mini_x = bar_x + if is_small { 410.0 } else { 745.0 };
        let mini_y = bar_y + 18.0 + 33.0 * index as f32;
        if let Some(base) = &art.small_base {
            base.blit(
                frame,
                0,
                0,
                base.width,
                base.height,
                mini_x * gs,
                mini_y * gs,
                base.width as f32 * base_scale * gs,
                base.height as f32 * gs,
            );
        }
        if let Some(tag) = &art.small_cymbol {
            let y0 = 28 * index;
            if y0 + 28 <= tag.height {
                tag.blit(
                    frame,
                    0,
                    y0,
                    30.min(tag.width),
                    28,
                    (mini_x - 30.0) * gs,
                    (mini_y - 3.0) * gs,
                    30.0 * gs,
                    28.0 * gs,
                );
            }
        }
        let share = dan_c_percent(earlier);
        let fill = if earlier.status == tja_core::DanExamStatus::BetterSuccess {
            art.rainbow.as_ref()
        } else {
            art.gauge
                .get(dan_c_gauge_type(earlier, share))
                .and_then(Option::as_ref)
        };
        if let Some(fill) = fill {
            // DrawExam's mini fill: scaled by 0.23875 (x, times the base's 0.34 when small) and 0.35185 (y).
            let src_w = ((share / 100.0) * fill.width as f64) as usize;
            let x_scale = 0.23875 * base_scale * if is_small { 0.94 } else { 1.0 };
            if src_w > 0 {
                fill.blit(
                    frame,
                    0,
                    0,
                    src_w.min(fill.width),
                    fill.height,
                    (mini_x + 3.0) * gs,
                    (mini_y + 2.0) * gs,
                    src_w as f32 * x_scale * gs,
                    fill.height as f32 * 0.35185 * gs,
                );
            }
        }
        // DrawMiniNumber(value, miniBarX + 11, miniBarY + 20, padding 14): gold digits when confirmed.
        crate::DanCertificateExams::draw_digit_run(
            frame,
            art.mini_number.as_ref(),
            art.mini_number_cell,
            earlier.value.floor().max(0.0) as i64,
            (mini_x + 11.0, mini_y + 20.0),
            14.0,
            1.0,
            1.0,
            earlier.status == tja_core::DanExamStatus::BetterSuccess,
            false,
            1.0,
            gs,
        );
    }

    // The song icon of an individual exam (ExamCymbol strip of the song; Dan_Cert.cs:723).
    if exam.exam.individual {
        if let Some(cymbol) = &art.exam_cymbol {
            let y0 = 41 * exam.song_index;
            if y0 + 41 <= cymbol.height {
                cymbol.blit(
                    frame,
                    0,
                    y0,
                    197.min(cymbol.width),
                    41,
                    (bar_x + 5.0) * gs,
                    (lower - 64.0) * gs,
                    197.0 * gs,
                    41.0 * gs,
                );
            }
        }
    }

    // Gauge: Game_DanC_Offset (259, 27) from the lower edge; rainbow once confirmed, else the
    // type by share. The small bar squeezes it to 0.32154.
    let percent = dan_c_percent(exam);
    let gauge_index = dan_c_gauge_type(exam, percent);
    let gauge = if confirmed {
        art.rainbow.as_ref()
    } else {
        art.gauge.get(gauge_index).and_then(Option::as_ref)
    };
    if let Some(gauge) = gauge {
        let src_w = ((percent / 100.0) * gauge.width as f64) as usize;
        // Dan_Cert.cs:819: an individual exam's bar (ExamChange) is squeezed to 0.663333 of its width, and
        // the small bar to 0.215 of that; the others are 1.0, or 0.32154 when small.
        let x_extend = match (exam.exam.individual, is_small) {
            (true, true) => 0.215 * 0.663_333_3,
            (true, false) => 0.663_333_3,
            (false, true) => 0.32154,
            (false, false) => 1.0,
        };
        if src_w > 0 {
            gauge.blit(
                frame,
                0,
                0,
                src_w.min(gauge.width),
                gauge.height,
                (bar_x + 259.0) * gs,
                (lower - 27.0 - gauge.height as f32) * gs,
                src_w as f32 * x_extend * gs,
                gauge.height as f32 * gs,
            );
        }
    }

    // Current value: Game_DanC_Number_Small_Number_Offset (285, 38); the small bar scales it
    // by 0.6 (x) and 0.8 (y), and the pitch is (int)(35 * 0.6) = 21 there.
    let amount = if exam.exam.less {
        exam.exam.red_value as f64 - exam.value
    } else {
        exam.value
    };
    let now = amount.floor().max(0.0) as i64;
    crate::DanCertificateExams::draw_digit_run(
        frame,
        art.number.as_ref(),
        art.number_cell,
        now,
        (bar_x + 285.0, lower - 38.0),
        (35.0 * small).trunc(),
        0.92 * small,
        0.92 * if is_small { 0.8 } else { 1.0 },
        confirmed,
        now == 0,
        1.0,
        gs,
    );

    // 以上/未満: ExamRange at (222 - width) from the bar, then the threshold right-aligned
    // against it with pitch (int)(41 * 0.47) = 19 (Game_DanC_ExamRange_Padding 49 before it).
    let red = exam.exam.red_value.max(0) as i64;
    let range_x = bar_x + 222.0 - art.exam_range_cell.0 as f32;
    let range_y = lower - 27.0 - art.exam_range_cell.1 as f32;
    if let Some(range) = &art.exam_range {
        let (w, h) = (
            art.exam_range_cell.0 as usize,
            art.exam_range_cell.1 as usize,
        );
        let row_y = usize::from(exam.exam.less) * h;
        if h > 0 && row_y + h <= range.height {
            range.blit(
                frame,
                0,
                row_y,
                w.min(range.width),
                h,
                range_x * gs,
                range_y * gs,
                w as f32 * gs,
                h as f32 * gs,
            );
        }
    }
    let threshold_pitch = 19.0;
    let threshold_x = bar_x + 222.0 - 49.0 - red.to_string().len() as f32 * threshold_pitch;
    crate::DanCertificateExams::draw_digit_run(
        frame,
        art.small_number.as_ref(),
        art.small_number_cell,
        red,
        (threshold_x, lower - 28.0),
        threshold_pitch,
        1.0,
        1.0,
        false,
        red == 0,
        1.0,
        gs,
    );

    // The exam's type: the strip at (222 - width + 22, -48) and its name centred at +144 (CLang).
    let (type_w, type_h) = (art.exam_type_size.0 as f32, art.exam_type_size.1 as f32);
    let type_x = bar_x + 222.0 - type_w + 22.0;
    let type_y = lower - 27.0 - 48.0 - type_h;
    if let Some(strip) = &art.exam_type {
        let (w, h) = (
            (type_w as usize).min(strip.width),
            (type_h as usize).min(strip.height),
        );
        strip.blit(
            frame,
            0,
            0,
            w,
            h,
            type_x * gs,
            type_y * gs,
            w as f32 * gs,
            h as f32 * gs,
        );
    }
    if let Some(font) = font {
        crate::fonts::draw_panel_text_string(
            font,
            frame,
            crate::dan_exam_label(exam.exam.kind),
            (bar_x + 222.0 - type_w + 144.0, lower - 82.0),
            (0.5, 0.5),
            14.0,
            1000.0,
            (0xFFFF_FFFF, 0xFF8B_4513),
            1.0,
            gs,
        );
    }

    // SetReached (Dan_Cert.cs:226-284): a 未満 exam is reached when it is not cleared, a 以上 exam when its
    // check fails. The gauge's check is in the notesremain block (Dan_Cert.cs:231-233): it runs only once
    // every note is judged. dan_notes_total counts the rolls, which the judged counts never include, so
    // the reference's gauge row is never reached.
    let reached = exam.status == tja_core::DanExamStatus::Failure
        && (exam.exam.kind != tja_core::DanExamType::Gauge || notes_done);
    if reached {
        if let Some(failed) = &art.failed {
            let x_extend = if is_small { 0.33 } else { 1.0 };
            failed.blit(
                frame,
                0,
                0,
                failed.width,
                failed.height,
                (bar_x + 259.0) * gs,
                (lower - 27.0 - failed.height as f32) * gs,
                failed.width as f32 * x_extend * gs,
                failed.height as f32 * gs,
            );
        }
    }
}
