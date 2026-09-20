//! tja-render: CPU rasterizer for the vertical slice. Produces ARGB8888
//! pixels for the platform shell to blit. Layout values come exclusively
//! from the config INI (OpenTaiko 1920x1080 defaults) — never from code.
//! The GPU (wgpu) path replaces the blit later; the scene model stays.

pub mod font;
pub mod ini;

pub use font::draw_text;
use ini::Ini;

/// OpenTaiko's gameplay layout in the 1920x1080 skin space. Every field is a
/// config default; the INI in the app asset overrides any of them.
#[derive(Debug, Clone)]
pub struct GameplayLayout {
    /// Skin resolution the coordinates are expressed in (PLAN #4).
    pub resolution_x: f32,
    pub resolution_y: f32,
    pub lane_y: f32,
    pub judge_x: f32,
    /// Pixels a note travels per beat at scroll=1 (OpenTaiko Game_Notes_Interval).
    pub px_per_beat: f32,
    pub note_radius: f32,
    pub big_note_radius: f32,
    pub note_color_don: u32,
    pub note_color_kat: u32,
    pub lane_color: u32,
    pub bar_color: u32,
    pub background_color: u32,
    pub drum_cx: f32,
    pub drum_cy: f32,
    pub drum_radius: f32,
    pub drum_face_color: u32,
    pub drum_rim_color: u32,
    pub drum_flash_frames: u32,
    /// Combo counter position in skin space (above the judge circle).
    pub combo_x: f32,
    pub combo_y: f32,
}

impl Default for GameplayLayout {
    fn default() -> Self {
        GameplayLayout {
            resolution_x: 1920.0,
            resolution_y: 1080.0,
            lane_y: 284.0,
            judge_x: 500.0,
            px_per_beat: 240.0,
            note_radius: 56.0,
            big_note_radius: 76.0,
            note_color_don: 0xFFE63C28,
            note_color_kat: 0xFF2FA8DC,
            lane_color: 0xFF101010,
            bar_color: 0xFF9C9C9C,
            background_color: 0xFF201818,
            drum_cx: 500.0,
            drum_cy: 900.0,
            drum_radius: 260.0,
            drum_face_color: 0xFFF5EFE6,
            drum_rim_color: 0xFF30281F,
            drum_flash_frames: 6,
            combo_x: 546.0,
            combo_y: 150.0,
        }
    }
}

impl GameplayLayout {
    /// Uniform scale for aspect-fit blitting into a differently sized buffer
    /// (PLAN #4: aspect fit, never stretch).
    pub fn scaled(&self, factor: f32) -> GameplayLayout {
        let mut out = self.clone();
        for value in [
            &mut out.resolution_x, &mut out.resolution_y, &mut out.lane_y,
            &mut out.judge_x, &mut out.px_per_beat, &mut out.note_radius,
            &mut out.big_note_radius, &mut out.drum_cx, &mut out.drum_cy,
            &mut out.drum_radius,
        ] {
            *value *= factor;
        }
        out
    }

    pub fn from_ini(text: &str) -> GameplayLayout {
        let ini = Ini::parse(text);
        let d = GameplayLayout::default();
        GameplayLayout {
            resolution_x: ini.f32("Gameplay", "resolution_x", d.resolution_x),
            resolution_y: ini.f32("Gameplay", "resolution_y", d.resolution_y),
            lane_y: ini.f32("Gameplay", "lane_y", d.lane_y),
            judge_x: ini.f32("Gameplay", "judge_x", d.judge_x),
            px_per_beat: ini.f32("Gameplay", "px_per_beat", d.px_per_beat),
            note_radius: ini.f32("Gameplay", "note_radius", d.note_radius),
            big_note_radius: ini.f32("Gameplay", "big_note_radius", d.big_note_radius),
            note_color_don: ini.u32_hex("Gameplay", "note_color_don", d.note_color_don),
            note_color_kat: ini.u32_hex("Gameplay", "note_color_kat", d.note_color_kat),
            lane_color: ini.u32_hex("Gameplay", "lane_color", d.lane_color),
            bar_color: ini.u32_hex("Gameplay", "bar_color", d.bar_color),
            background_color: ini.u32_hex("Gameplay", "background_color", d.background_color),
            drum_cx: ini.f32("Gameplay", "drum_cx", d.drum_cx),
            drum_cy: ini.f32("Gameplay", "drum_cy", d.drum_cy),
            drum_radius: ini.f32("Gameplay", "drum_radius", d.drum_radius),
            drum_face_color: ini.u32_hex("Gameplay", "drum_face_color", d.drum_face_color),
            drum_rim_color: ini.u32_hex("Gameplay", "drum_rim_color", d.drum_rim_color),
            drum_flash_frames: ini.f32("Gameplay", "drum_flash_frames", d.drum_flash_frames as f32)
                as u32,
            combo_x: ini.f32("Gameplay", "combo_x", d.combo_x),
            combo_y: ini.f32("Gameplay", "combo_y", d.combo_y),
        }
    }
}

/// ARGB8888 pixel buffer in the skin resolution space.
pub struct Frame<'a> {
    pub pixels: &'a mut [u32],
    pub width: usize,
    pub height: usize,
}

impl<'a> Frame<'a> {
    pub fn new(pixels: &'a mut [u32], width: usize, height: usize) -> Frame<'a> {
        Frame { pixels, width, height }
    }

    pub fn fill(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    pub fn set(&mut self, x: i32, y: i32, color: u32) {
        if x < 0 || y < 0 || x >= self.width as i32 || y >= self.height as i32 {
            return;
        }
        self.pixels[y as usize * self.width + x as usize] = color;
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let x0 = x.max(0.0) as i32;
        let y0 = y.max(0.0) as i32;
        let x1 = ((x + w).min(self.width as f32)) as i32;
        let y1 = ((y + h).min(self.height as f32)) as i32;
        for yy in y0..y1 {
            for xx in x0..x1 {
                self.set(xx, yy, color);
            }
        }
    }

    /// Scanline circle: alpha-composites over what is already drawn.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: u32) {
        if radius <= 0.0 {
            return;
        }
        let y0 = (cy - radius).floor().max(0.0) as i32;
        let y1 = ((cy + radius).ceil() as i32).min(self.height as i32 - 1);
        let alpha = ((color >> 24) & 0xFF) as f32 / 255.0;
        let (nr, ng, nb) = (red(color), green(color), blue(color));
        for yy in y0..=y1 {
            let dy = yy as f32 - cy;
            let half_width = (radius * radius - dy * dy).sqrt();
            if !half_width.is_finite() || half_width < 0.0 {
                continue;
            }
            let x0 = (cx - half_width).ceil().max(0.0) as i32;
            let x1 = ((cx + half_width).floor() as i32).min(self.width as i32 - 1);
            for xx in x0..=x1 {
                let idx = yy as usize * self.width + xx as usize;
                let dst = self.pixels[idx];
                let blended = blend(dst, nr, ng, nb, alpha);
                self.pixels[idx] = blended;
            }
        }
    }
}

/// RGBA texture decoded from a skin asset. Pixels are straight-alpha ARGB u32.
#[derive(Clone, Debug)]
pub struct Texture {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl Texture {
    /// Solid-colour texture (used for empty fallbacks).
    pub fn solid(width: usize, height: usize, color: u32) -> Texture {
        Texture { width, height, pixels: vec![color; width * height] }
    }

    /// Nearest-neighbour scaled blit of the source rect onto the frame.
    /// Per-pixel alpha compositing; realtime-safe (no allocation).
    #[allow(clippy::too_many_arguments)]
    pub fn blit(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
    ) {
        self.blit_with_opacity(frame, sx, sy, sw, sh, dx, dy, dw, dh, 1.0);
    }

    /// Nearest-neighbour blit with an additional opacity multiplier.
    /// Unlike `blit`, this path composites the source alpha so scene
    /// transitions can fade without replacing the pixels below them.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_with_opacity(
        &self,
        frame: &mut Frame,
        sx: usize,
        sy: usize,
        sw: usize,
        sh: usize,
        dx: f32,
        dy: f32,
        dw: f32,
        dh: f32,
        opacity: f32,
    ) {
        if dw <= 0.0 || dh <= 0.0 || sw == 0 || sh == 0 {
            return;
        }
        let opacity = opacity.clamp(0.0, 1.0);
        if opacity == 0.0 {
            return;
        }
        let x0 = dx.max(0.0);
        let y0 = dy.max(0.0);
        let x1 = (dx + dw).min(frame.width as f32);
        let y1 = (dy + dh).min(frame.height as f32);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let xr = sw as f32 / dw;
        let yr = sh as f32 / dh;
        let mut yy = y0;
        while yy < y1 {
            let sy_i = sy + (((yy - dy) * yr) as usize).min(sh - 1);
            let mut xx = x0;
            while xx < x1 {
                let sx_i = sx + (((xx - dx) * xr) as usize).min(sw - 1);
                let color = self.pixels[sy_i * self.width + sx_i];
                let a = (color >> 24) & 0xFF;
                if a == 0 {
                    xx += 1.0;
                    continue;
                }
                let alpha = (a as f32 / 255.0) * opacity;
                let blended = blend_colors(
                    frame.pixels[yy as usize * frame.width + xx as usize],
                    red(color),
                    green(color),
                    blue(color),
                    alpha,
                );
                frame.set(xx as i32, yy as i32, blended);
                xx += 1.0;
            }
            yy += 1.0;
        }
    }
}

fn red(c: u32) -> u32 {
    (c >> 16) & 0xFF
}

fn green(c: u32) -> u32 {
    (c >> 8) & 0xFF
}

fn blue(c: u32) -> u32 {
    c & 0xFF
}

pub fn blend_colors(dst: u32, r: u32, g: u32, b: u32, alpha: f32) -> u32 {
    blend(dst, r, g, b, alpha)
}

fn blend(dst: u32, r: u32, g: u32, b: u32, alpha: f32) -> u32 {
    let dr = (red(dst) as f32 * (1.0 - alpha) + r as f32 * alpha) as u32;
    let dg = (green(dst) as f32 * (1.0 - alpha) + g as f32 * alpha) as u32;
    let db = (blue(dst) as f32 * (1.0 - alpha) + b as f32 * alpha) as u32;
    0xFF00_0000 | (dr.min(255) << 16) | (dg.min(255) << 8) | db.min(255)
}

/// Note snapshot the scene draws (plain data so any engine snapshot can feed it).
#[derive(Clone, Copy, Debug)]
pub struct NoteDraw {
    pub x: f32,
    pub y: f32,
    pub radius: f32,
    pub don: bool,
}

/// One gameplay frame's drawable state.
pub struct SceneState {
    pub notes: Vec<NoteDraw>,
    /// Bar-line x positions at the current clock time.
    pub bars: Vec<f32>,
    pub don_flash: bool,
    pub kat_flash: bool,
    /// GOGO time active (lane background swap).
    pub gogo: bool,
    /// Current combo count (0 hides the counter).
    pub combo: u32,
}

impl SceneState {
    pub fn empty() -> SceneState {
        SceneState {
            notes: Vec::new(),
            bars: Vec::new(),
            don_flash: false,
            kat_flash: false,
            gogo: false,
            combo: 0,
        }
    }
}

/// Draw one gameplay frame per OpenTaiko's draw order:
/// background → lane → bar lines → notes → judge frame → drum → hit flash.
pub fn draw_gameplay(frame: &mut Frame, layout: &GameplayLayout, state: &SceneState) {
    frame.fill(layout.background_color);

    // lane band
    let lane_height = layout.note_radius * 2.0 + 24.0;
    frame.fill_rect(
        0.0,
        layout.lane_y - lane_height / 2.0,
        layout.resolution_x,
        lane_height,
        layout.lane_color,
    );

    // bar lines
    for x in &state.bars {
        frame.fill_rect(*x, layout.lane_y - lane_height / 2.0, 3.0, lane_height, layout.bar_color);
    }

    // notes
    for note in &state.notes {
        let color = if note.don { layout.note_color_don } else { layout.note_color_kat };
        frame.fill_circle(note.x, note.y, note.radius, color);
    }

    // Combo counter (temporary font drawing until Combo textures land):
    // dark outline offsets keep it readable over the lane.
    if state.combo > 0 {
        let text = state.combo.to_string();
        let (cx, cy, cs) = (layout.combo_x, layout.combo_y, 4.0);
        for (ox, oy) in [(-2.0, 0.0), (2.0, 0.0), (0.0, -2.0), (0.0, 2.0)] {
            draw_text(frame, &text, cx + ox, cy + oy, cs, 0xFF000000);
        }
        draw_text(frame, &text, cx, cy, cs, 0xFFFFFFFF);
    }

    // judge frame ring
    frame.fill_circle(layout.judge_x, layout.lane_y, layout.note_radius + 10.0, 0xFF30_30_30);
    frame.fill_circle(layout.judge_x, layout.lane_y, layout.note_radius - 4.0, 0xFF18_18_18);

    // touch drum (Daijiro-style lower drum, config-placed)
    let flash = state.don_flash || state.kat_flash;
    let flash_grow = if flash { 14.0 } else { 0.0 };
    frame.fill_circle(
        layout.drum_cx,
        layout.drum_cy,
        layout.drum_radius + flash_grow / 2.0,
        layout.drum_rim_color,
    );
    let face_color = if flash {
        blend(layout.drum_face_color, 0xFF, 0xD0, 0x60, 0.45)
    } else {
        layout.drum_face_color
    };
    frame.fill_circle(
        layout.drum_cx,
        layout.drum_cy,
        layout.drum_radius - 14.0 + flash_grow,
        face_color,
    );
}

/// x of a chip at `chip_time` judged at `now`, per OpenTaiko normal scroll
/// (one beat = px_per_beat at scroll 1).
pub fn note_x(layout: &GameplayLayout, chip_time_ms: f64, now_ms: f64, bpm: f64, scroll: f32) -> f32 {
    let beats = (chip_time_ms - now_ms) * bpm / 60000.0;
    layout.judge_x + (beats as f32) * layout.px_per_beat * scroll
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_approach_the_judge_line_over_time() {
        let layout = GameplayLayout::default();
        let x_future = note_x(&layout, 1000.0, 500.0, 120.0, 1.0);
        let x_now = note_x(&layout, 1000.0, 1000.0, 120.0, 1.0);
        assert!(x_future > layout.judge_x);
        assert_eq!(x_now, layout.judge_x);
        // 500ms at 120bpm = exactly one beat
        assert!((x_future - layout.judge_x - layout.px_per_beat).abs() < 1e-3);
    }

    #[test]
    fn circle_rasterizer_stays_inside_bounds() {
        let mut px = vec![0xFF00_00_00u32; 100 * 100];
        {
            let mut frame = Frame::new(&mut px, 100, 100);
            frame.fill_circle(50.0, 50.0, 30.0, 0xFFFF0000);
            frame.fill_circle(-10.0, 50.0, 30.0, 0xFF00FF00); // clipped
        }
        let reds = px.iter().filter(|&&p| p == 0xFFFF0000).count();
        assert!(reds > 1000 && reds < 100 * 100);
        // clipped circle drew nothing off-screen (no panic is the real check)
    }

    #[test]
    fn texture_opacity_composites_source_alpha() {
        let mut px = vec![0xFF00_00FFu32];
        let texture = Texture::solid(1, 1, 0x80FF_0000);
        {
            let mut frame = Frame::new(&mut px, 1, 1);
            texture.blit_with_opacity(&mut frame, 0, 0, 1, 1, 0.0, 0.0, 1.0, 1.0, 1.0);
        }
        let red = (px[0] >> 16) & 0xFF;
        let blue = px[0] & 0xFF;
        assert!(red >= 127 && red <= 128);
        assert!(blue >= 126 && blue <= 128);
    }

    #[test]
    fn config_overrides_apply() {
        let layout = GameplayLayout::from_ini("[Gameplay]\njudge_x=640\nnote_color_don=#00FF00\n");
        assert_eq!(layout.judge_x, 640.0);
        assert_eq!(layout.note_color_don, 0xFF00FF00); // 6-digit gains opaque alpha
        assert_eq!(layout.px_per_beat, GameplayLayout::default().px_per_beat);
    }
}
