//! Result screen skin: textures + layout values from ResultConfig.ini, drawn
//! per OpenTaiko CStage結果画面 / CActResultParameterPanel (reference commit
//! `56904e4`). Coordinates are in the skin's 1920x1080 space.

use tja_core::PlayResultTja;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::texture;

pub struct ResultSkin {
    pub background: Texture,
    pub panel: Texture,
    pub header: Option<Texture>,
    /// Count digits: 11 columns x 2 rows (row 0 = small digits).
    pub number: Texture,
    /// Score digits: 10 columns x 1 row.
    pub score_number: Texture,
    pub gauge_base: Option<Texture>,
    pub gauge_fill: Texture,
    pub gauge_fill_rect: (u32, u32, u32, u32),
    pub difficulty_bar: Option<Texture>,
    pub values: HashMap<String, String>,
}

use std::collections::HashMap;

impl ResultSkin {
    pub fn load(dir: &std::path::Path) -> Result<ResultSkin, String> {
        let config = SkinConfig::load(dir)?;
        let base = dir.join("Graphics/6_Result");
        Ok(ResultSkin {
            background: texture::from_file(&base.join("Background.png")).map_err(|e| e.to_string())?,
            panel: texture::from_file(&base.join("Panel.png")).map_err(|e| e.to_string())?,
            header: texture::from_file(&base.join("Header.png")).ok(),
            number: texture::from_file(&base.join("Number.png")).map_err(|e| e.to_string())?,
            score_number: texture::from_file(&base.join("Score_Number.png"))
                .map_err(|e| e.to_string())?,
            gauge_base: texture::from_file(&base.join("Gauge_Base.png")).ok(),
            gauge_fill: texture::from_file(&base.join("Gauge.png")).map_err(|e| e.to_string())?,
            gauge_fill_rect: config
                .rect4("Result_Gauge_Rect", (0, 0, 730, 54)),
            difficulty_bar: texture::from_file(&base.join("DifficultyBar.png")).ok(),
            values: config.values_snapshot(),
        })
    }

    fn pos(&self, key: &str, player: usize) -> (f32, f32) {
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

    fn interval(&self, key: &str) -> f32 {
        self.values
            .get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    /// Draw the whole result screen into `frame` (already scaled to buffer).
    /// `gs` = global skin-space → buffer scale.
    pub fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        result: &PlayResultTja,
        _now_ms: f64,
        anim: f32,
    ) {
        // Count-up animation: numbers roll from 0 to their final value
        // (OpenTaiko's CActResultParameterPanel counter, sliced to one phase).
        let anim_count = |v: i64| -> i64 { (v as f32 * anim.clamp(0.0, 1.0)).round() as i64 };
        let score = anim_count(result.score);
        let perfect = anim_count(result.perfect);
        let good = anim_count(result.good);
        let bad = anim_count(result.bad);
        let roll_hits = anim_count(result.roll_hits);
        let max_combo = anim_count(result.max_combo);
        let p = 0usize; // 1P

        // background + panel + header
        self.background.blit(frame, 0, 0, self.background.width, self.background.height, 0.0, 0.0, frame.width as f32, frame.height as f32);
        self.panel.blit(frame, 0, 0, self.panel.width, self.panel.height, 0.0, 0.0, frame.width as f32, frame.height as f32);
        if let Some(header) = &self.header {
            header.blit(
                frame,
                0,
                0,
                header.width,
                header.height,
                0.0,
                0.0,
                header.width as f32 * gs,
                header.height as f32 * gs,
            );
        }

        // difficulty bar
        if let Some(bar) = &self.difficulty_bar {
            let (bx, by) = self.pos("Result_DifficultyBar", p);
            let dims: Vec<f32> = self
                .values
                .get("Result_DifficultyBar_Size")
                .map(|v| v.split(',').map(|s| s.trim().parse::<f32>().unwrap_or(0.0)).collect())
                .unwrap_or_default();
            let dw = dims.first().copied().unwrap_or(277.0) * gs;
            let dh = dims.get(1).copied().unwrap_or(81.0) * gs;
            bar.blit(frame, 0, 0, bar.width, bar.height, bx * gs, by * gs, dw, dh);
        }

        // soul gauge: base + fill cropped by gauge fraction (Result_Gauge_Rect)
        let (gx, gy) = self.pos("Result_Gauge", p);
        if let Some(base) = &self.gauge_base {
            base.blit(
                frame,
                0,
                0,
                base.width,
                base.height,
                self.gauge_base_x(p) * gs,
                self.gauge_base_y(p) * gs,
                base.width as f32 * gs,
                base.height as f32 * gs,
            );
        }
        let (rx, ry, rw, rh) = self.gauge_fill_rect;
        let gauge = result.gauge as f32;
        let fill_w = (rw as f32 * (gauge / 100.0).clamp(0.0, 1.0)) as usize;
        self.gauge_fill.blit(
            frame,
            rx as usize,
            ry as usize,
            fill_w,
            rh as usize,
            (gx + rx as f32) * gs,
            (gy + ry as f32) * gs,
            fill_w as f32 * gs,
            rh as f32 * gs,
        );

        // score digits (Result_Score_Number: 10 columns, centre-anchored runs)
        let score_interval = self.interval("Result_Score_Number_Interval");
        let score_cell = self.score_number.width as f32 / 10.0;
        let score_h = self.score_number.height as f32;
        self.draw_number_right(
            frame,
            &self.score_number,
            score,
            10,
            self.pos("Result_Score", p).0 * gs,
            self.pos("Result_Score", p).1 * gs,
            score_interval * gs,
            score_cell * gs,
            score_h * gs,
            0,
        );

        // judgement counts (Result_Number: 11 columns x 2 rows, small row 0)
        let num_cell_w = self.number.width as f32 / 11.0;
        let num_cell_h = self.number.height as f32 / 2.0;
        let count_interval = self.interval("Result_Number_Interval");
        let rows: [(&str, i64); 5] = [
            ("Result_Perfect", perfect),
            ("Result_Good", good),
            ("Result_Miss", bad),
            ("Result_Roll", roll_hits),
            ("Result_MaxCombo", max_combo),
        ];
        for (key, value) in rows {
            let (cx, cy) = self.pos(key, p);
            self.draw_count_digits(
                frame,
                value,
                cx * gs,
                cy * gs,
                count_interval * gs,
                num_cell_w * gs,
                num_cell_h * gs,
            );
        }
    }

    fn gauge_base_x(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_X")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    fn gauge_base_y(&self, player: usize) -> f32 {
        self.values
            .get("Result_Gauge_Base_Y")
            .and_then(|v| v.split(',').nth(player))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0.0)
    }

    /// Score digits: right-anchored centre-based runs like tスコア文字表示.
    #[allow(clippy::too_many_arguments)]
    fn draw_number_right(
        &self,
        frame: &mut Frame,
        tex: &Texture,
        value: i64,
        columns: usize,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
        _row: usize,
    ) {
        let digits = split_digits(value);
        for (j, d) in digits.iter().enumerate() {
            let dx = x - interval * j as f32 - cell_w / 2.0;
            let dy = y - cell_h / 2.0;
            tex.blit(
                frame,
                (*d as usize) * (tex.width / columns),
                0,
                tex.width / columns,
                tex.height,
                dx,
                dy,
                cell_w,
                cell_h,
            );
        }
    }

    /// Count digits: small row of Number.png with the OpenTaiko right shift.
    fn draw_count_digits(
        &self,
        frame: &mut Frame,
        value: i64,
        x: f32,
        y: f32,
        interval: f32,
        cell_w: f32,
        cell_h: f32,
    ) {
        let digits = split_digits(value);
        let right_shift = cell_w * 2.0;
        for (j, d) in digits.iter().enumerate() {
            let cx = x - interval * j as f32 + right_shift;
            let cy = y;
            self.number.blit(
                frame,
                (*d as usize) * (self.number.width / 11),
                0,
                self.number.width / 11,
                self.number.height / 2,
                cx - cell_w / 2.0,
                cy - cell_h / 2.0,
                cell_w,
                cell_h,
            );
        }
    }
}

fn split_digits(mut value: i64) -> Vec<usize> {
    // Least-significant digit first (CConversion.SeparateDigits order).
    if value < 0 {
        value = 0;
    }
    let mut out = Vec::new();
    loop {
        out.push((value % 10) as usize);
        value /= 10;
        if value == 0 {
            break;
        }
    }
    if out.is_empty() {
        out.push(0);
    }
    out
}
