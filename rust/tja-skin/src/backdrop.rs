//! Shared OpenTaiko genre-backdrop drawing.

use tja_render::{Frame, Texture};

pub const GENRE_BACKGROUND_COUNT: usize = 11;
pub const GENRE_BACKGROUND_FADE_MS: f64 = 600.0;
pub const GENRE_BACKGROUND_SCROLL_PX_PER_SEC: f32 = 60.0;

/// Draw one horizontally tiled 1920x1080 backdrop in skin coordinates.
/// `tint` is OpenTaiko's `CTexture.color4` equivalent.
pub(crate) fn draw_tiled(
    backgrounds: &[Option<Texture>],
    frame: &mut Frame,
    gs: f32,
    index: usize,
    now_ms: f64,
    opacity: f32,
    tint: u32,
) {
    let Some(texture) = backgrounds.get(index).and_then(|texture| texture.as_ref()) else {
        return;
    };
    if texture.height == 0 {
        return;
    }
    let logical_height = 1080.0;
    let logical_width = 1920.0;
    let tile_width = texture.width as f32 * logical_height / texture.height as f32;
    if tile_width <= 0.0 {
        return;
    }
    let scroll =
        ((now_ms.max(0.0) as f32 / 1000.0) * GENRE_BACKGROUND_SCROLL_PX_PER_SEC) % tile_width;
    let mut x = -scroll;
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
