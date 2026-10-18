//! Small sprite-sheet number helpers shared by select and difficulty scenes.

use tja_render::font::GlyphFont;
use tja_render::{decimal_digits, Frame, Texture};

/// Draw a decimal value from a ten-cell horizontal number sheet. The origin is
/// the top-left of the rendered number; `interval` is the configured advance
/// between cells in skin pixels.
pub(crate) fn draw_number(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    x: f32,
    y: f32,
    interval: f32,
    scale: f32,
) {
    draw_digits(
        texture,
        frame,
        value,
        (x, y),
        (interval, 0.0),
        scale,
        0xFFFF_FFFF,
        false,
    );
}

/// OpenTaiko's board uses `j - digit_count / 2.0` for the least-significant
/// first digit positions (CStageSongSelect.tBoardNumberDraw).
pub(crate) fn draw_number_with_offsets(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    x: f32,
    y: f32,
    interval: (f32, f32),
    scale: f32,
) {
    let mut digits = [0u8; 20];
    let count = decimal_digits(value.max(0) as u64, &mut digits) as f32;
    draw_number_from_right(
        texture,
        frame,
        value,
        (x + interval.0 * count / 2.0, y + interval.1 * count / 2.0),
        interval,
        scale,
    );
}

/// CActSelectSongInfo: draw the units digit at the configured origin, then
/// step left/up by SongSelect_Bpm_Interval for each higher decimal place.
pub(crate) fn draw_number_from_right(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    position: (f32, f32),
    interval: (f32, f32),
    scale: f32,
) {
    draw_digits(
        texture,
        frame,
        value,
        position,
        (-interval.0, -interval.1),
        scale,
        0xFFFF_FFFF,
        true,
    );
}

pub(crate) fn draw_number_tinted(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    position: (f32, f32),
    interval: f32,
    scale: f32,
    tint: u32,
) {
    draw_digits(
        texture,
        frame,
        value,
        position,
        (interval, 0.0),
        scale,
        tint,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_digits(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    position: (f32, f32),
    step: (f32, f32),
    scale: f32,
    tint: u32,
    least_significant_first: bool,
) {
    let (x, y) = position;
    let cell_height = texture.height;
    if cell_height == 0 || texture.width < 10 || scale <= 0.0 {
        return;
    }
    let mut digits = [0u8; 20];
    let count = decimal_digits(value.max(0) as u64, &mut digits);
    for index in 0..count {
        let digit = if least_significant_first {
            &digits[count - index - 1]
        } else {
            &digits[index]
        };
        let source_start = ((*digit as f32 * texture.width as f32 / 10.0).round() as usize)
            .min(texture.width.saturating_sub(1));
        let source_end = (((*digit as usize + 1) as f32 * texture.width as f32 / 10.0).round()
            as usize)
            .min(texture.width);
        let source_width = source_end.saturating_sub(source_start);
        if source_width == 0 {
            continue;
        }
        texture.blit_tinted(
            frame,
            source_start,
            0,
            source_width,
            cell_height,
            (x + index as f32 * step.0) * scale,
            (y + index as f32 * step.1) * scale,
            source_width as f32 * scale,
            cell_height as f32 * scale,
            tint,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_outlined_text(
    font: &mut GlyphFont,
    frame: &mut Frame,
    text: &str,
    center_x: f32,
    top_y: f32,
    size: f32,
    fill: u32,
    outline: u32,
    radius: f32,
) {
    let text_left = center_x - font.measure_text(text, size) / 2.0;
    font.draw_outlined_text(frame, text, text_left, top_y, size, fill, outline, radius);
}

#[cfg(test)]
mod tests {
    use super::draw_number_with_offsets;
    use tja_render::{Frame, Texture};

    #[test]
    fn board_numbers_follow_open_taiko_count_centering_and_step_left() {
        let pixels = (0..10)
            .map(|digit| 0xFF00_0000 | (digit as u32 + 1))
            .collect();
        let sheet = Texture::from_argb(10, 1, pixels);
        let mut output = vec![0; 32];
        {
            let mut frame = Frame::new(&mut output, 32, 1);
            draw_number_with_offsets(&sheet, &mut frame, 21, 10.0, 0.0, (8.0, 0.0), 1.0);
        }
        assert_eq!(output[10], 0xFF00_0003);
        assert_eq!(output[18], 0xFF00_0002);
        assert_eq!(output[2], 0);
    }
}
