//! Shared OpenTaiko genre-backdrop drawing.

use tja_render::{Frame, Texture};

pub const GENRE_BACKGROUND_COUNT: usize = 11;
pub const GENRE_BACKGROUND_FADE_MS: f64 = 600.0;
pub const GENRE_BACKGROUND_SCROLL_INTERVAL_MS: f64 = 30.0;

/// Draw one horizontally tiled backdrop in the skin's logical coordinates.
/// `tint` is OpenTaiko's `CTexture.color4` equivalent.
// Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_tiled(
    backgrounds: &[Option<Texture>],
    frame: &mut Frame,
    gs: f32,
    index: usize,
    resolution: (f32, f32),
    elapsed_ms: f64,
    opacity: f32,
    tint: u32,
) {
    let Some(texture) = backgrounds.get(index).and_then(|texture| texture.as_ref()) else {
        return;
    };
    let (logical_width, logical_height) = resolution;
    if !logical_width.is_finite()
        || !logical_height.is_finite()
        || logical_width <= 0.0
        || logical_height <= 0.0
    {
        return;
    }
    let Some(tile_width) = backdrop_tile_width(texture.width, texture.height, logical_height)
    else {
        return;
    };
    let scroll = scroll_offset(elapsed_ms, tile_width);
    let mut x = -scroll;
    let second_tile_x = x + tile_width;
    if opacity == 1.0
        && tint & 0x00FF_FFFF == 0x00FF_FFFF
        && tile_width * gs == frame.width as f32
        && logical_height * gs == frame.height as f32
        && texture.blit_tiled_three_to_two(
            frame,
            scroll * texture.width as f32 / tile_width,
            second_tile_x * gs,
        )
    {
        return;
    }
    while x < logical_width {
        texture.blit_tinted_with_opacity(
            frame,
            0,
            0,
            texture.width,
            texture.height,
            x * gs,
            0.0,
            tile_width * gs,
            logical_height * gs,
            opacity,
            tint,
        );
        x += tile_width;
    }
}

pub(crate) fn opaque_tiled_background_covers_frame(
    texture: &Texture,
    resolution: (f32, f32),
    gs: f32,
    frame_width: usize,
    frame_height: usize,
) -> bool {
    let (logical_width, logical_height) = resolution;
    texture.opaque
        && logical_width.is_finite()
        && logical_width > 0.0
        && gs.is_finite()
        && gs > 0.0
        && backdrop_tile_width(texture.width, texture.height, logical_height)
            .is_some_and(|tile_width| tile_width * gs == frame_width as f32)
        && logical_height * gs == frame_height as f32
}

fn backdrop_tile_width(
    texture_width: usize,
    texture_height: usize,
    logical_height: f32,
) -> Option<f32> {
    if texture_height == 0 || !logical_height.is_finite() || logical_height <= 0.0 {
        return None;
    }
    let width = texture_width as f32 * logical_height / texture_height as f32;
    (width.is_finite() && width > 0.0).then_some(width)
}

fn scroll_offset(elapsed_ms: f64, tile_width: f32) -> f32 {
    ((elapsed_ms.max(0.0) / GENRE_BACKGROUND_SCROLL_INTERVAL_MS) % tile_width as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_keeps_opentaiko_scroll_speed_with_subpixel_steps() {
        let resolution = (1280.0, 720.0);
        let tile_width = backdrop_tile_width(1920, 1080, resolution.1).unwrap();

        assert_eq!(tile_width, 1280.0);
        assert_eq!(scroll_offset(0.0, tile_width), 0.0);
        assert!((scroll_offset(15.0, tile_width) - 0.5).abs() < f32::EPSILON);
        assert!((scroll_offset(29.0, tile_width) - (29.0 / 30.0)).abs() < f32::EPSILON);
        assert_eq!(scroll_offset(30.0, tile_width), 1.0);
        assert_eq!(scroll_offset(60.0, tile_width), 2.0);
        assert_eq!(scroll_offset(30.0 * tile_width as f64, tile_width), 0.0);
    }

    #[test]
    fn opaque_tiled_background_can_skip_the_underlying_full_screen_draws() {
        let opaque = Texture::from_argb(
            4,
            2,
            (0..8)
                .map(|index| 0xFF00_0000 | (index as u32 * 0x0003_0507))
                .collect(),
        );
        let transparent = Texture::from_argb(
            4,
            2,
            [
                0xFF00_0001,
                0x0000_0002,
                0xFF00_0003,
                0xFF00_0004,
                0xFF00_0005,
                0xFF00_0006,
                0xFF00_0007,
                0xFF00_0008,
            ]
            .to_vec(),
        );
        assert!(opaque_tiled_background_covers_frame(
            &opaque,
            (4.0, 2.0),
            1.0,
            4,
            2,
        ));
        assert!(!opaque_tiled_background_covers_frame(
            &transparent,
            (4.0, 2.0),
            1.0,
            4,
            2,
        ));
        assert!(!opaque_tiled_background_covers_frame(
            &opaque,
            (4.0, 2.0),
            1.0,
            5,
            2,
        ));

        let backgrounds = vec![Some(opaque)];
        let mut with_underlay = vec![0xFF10_1010; 8];
        let mut without_underlay = vec![0xFFAA_BBCC; 8];
        draw_tiled(
            &backgrounds,
            &mut Frame::new(&mut with_underlay, 4, 2),
            1.0,
            0,
            (4.0, 2.0),
            30.0,
            1.0,
            0xFFFF_FFFF,
        );
        draw_tiled(
            &backgrounds,
            &mut Frame::new(&mut without_underlay, 4, 2),
            1.0,
            0,
            (4.0, 2.0),
            30.0,
            1.0,
            0xFFFF_FFFF,
        );
        assert_eq!(without_underlay, with_underlay);
    }
}
