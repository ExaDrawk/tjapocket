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

/// OpenTaiko's select board numbers place the least-significant digit at the
/// configured anchor and step left/up for each more-significant digit.
pub(crate) fn draw_number_with_offsets(
    texture: &Texture,
    frame: &mut Frame,
    value: i32,
    x: f32,
    y: f32,
    interval: (f32, f32),
    scale: f32,
) {
    draw_digits(
        texture,
        frame,
        value,
        (x, y),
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
    for (dx, dy) in [
        (-radius, -radius),
        (0.0, -radius),
        (radius, -radius),
        (-radius, 0.0),
        (radius, 0.0),
        (-radius, radius),
        (0.0, radius),
        (radius, radius),
    ] {
        font.draw_text_centered(frame, text, center_x + dx, top_y + dy, size, outline);
    }
    font.draw_text_centered(frame, text, center_x, top_y, size, fill);
}

#[cfg(test)]
mod tests {
    use super::draw_number_with_offsets;
    use tja_render::{Frame, Texture};

    #[test]
    fn board_numbers_anchor_the_ones_digit_and_step_left() {
        let pixels = (0..10)
            .map(|digit| 0xFF00_0000 | (digit as u32 + 1))
            .collect();
        let sheet = Texture::from_argb(10, 1, pixels);
        let mut output = vec![0; 16];
        {
            let mut frame = Frame::new(&mut output, 16, 1);
            draw_number_with_offsets(&sheet, &mut frame, 21, 10.0, 0.0, (8.0, 0.0), 1.0);
        }
        assert_eq!(output[10], 0xFF00_0002);
        assert_eq!(output[2], 0xFF00_0003);
    }
}
