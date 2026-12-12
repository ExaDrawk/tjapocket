//! Sprite placement shared by every Lua-facing texture draw (CTexture.t2DDraw / t2DScaledDraw).
//!
//! A source rectangle is drawn with its top-left corner at (x, y) and a signed size (dw, dh):
//! a negative size mirrors the quad, and the rotation turns it about the centre of the quad. The
//! mapping (sign of the angle, the 180-degree turn for a vertical flip, linear sampling for rotated
//! or mirrored quads) is the one `tja-skin`'s `resolve_sprite` already matches against PC captures.

use crate::{BlendMode, Frame, Texture};

/// The state CTexture applies to every draw: `color4` alpha (opacity), `color4` RGB (tint),
/// `fZAxisCenterRotate` and the blend mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteStyle {
    /// Compositing opacity, 0..1 (`_opacity / 255`).
    pub opacity: f32,
    /// ARGB tint whose alpha byte is 255 (so it does not multiply the opacity again); `None` = white.
    pub tint: Option<u32>,
    /// Rotation about the quad centre in degrees, counter-clockwise as CTexture defines it.
    pub rotation_degrees: f32,
    pub blend: BlendMode,
}

impl Default for SpriteStyle {
    fn default() -> Self {
        SpriteStyle {
            opacity: 1.0,
            tint: None,
            rotation_degrees: 0.0,
            blend: BlendMode::Normal,
        }
    }
}

/// Tint from 0..1 colour components (`Color4(r, g, b, 1)`): each channel rounds to a byte and is
/// clamped like the GPU does. White maps to `None` so the identity path stays cheap.
pub fn tint_from_unit_rgb(red: f32, green: f32, blue: f32) -> Option<u32> {
    let byte = |v: f32| -> u32 {
        if v.is_nan() {
            0
        } else {
            (v * 255.0).round().clamp(0.0, 255.0) as u32
        }
    };
    let (r, g, b) = (byte(red), byte(green), byte(blue));
    if (r, g, b) == (255, 255, 255) {
        None
    } else {
        Some(0xFF00_0000 | (r << 16) | (g << 8) | b)
    }
}

/// A drawn quad in Frame space: positive geometry plus the mirror and the screen rotation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenQuad {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    /// Mirror the source horizontally before rotating.
    pub flip_x: bool,
    /// Rotation about the quad centre in Frame's downward-positive space (already negated from CTexture's).
    pub rotation_degrees: f32,
}

/// The one mapping from a CTexture-style signed quad to a [`ScreenQuad`]: the top-left corner `(x, y)`
/// with the signed size `(dw, dh)`, rotated by CTexture's `angle` (counter-clockwise). A negative size
/// mirrors the quad; a vertical mirror equals a 180-degree turn plus the opposite horizontal mirror,
/// which both backends can express. Shared by the Lua texture path and the hand-written Lua sprite path.
pub fn screen_quad(x: f32, y: f32, dw: f32, dh: f32, rotation_degrees: f32) -> ScreenQuad {
    ScreenQuad {
        left: x + dw.min(0.0),
        top: y + dh.min(0.0),
        width: dw.abs(),
        height: dh.abs(),
        flip_x: (dw < 0.0) != (dh < 0.0),
        // CTexture rotates in an upward-positive GL space; Frame is downward-positive, so the angle flips.
        rotation_degrees: -rotation_degrees + if dh < 0.0 { 180.0 } else { 0.0 },
    }
}

/// Blits `source` (x, y, w, h in texels) onto `quad`. Mirrored or rotated quads take the linear
/// rotated path, others the axis-aligned path.
pub fn draw_quad(
    frame: &mut Frame,
    texture: &Texture,
    source: (usize, usize, usize, usize),
    quad: ScreenQuad,
    opacity: f32,
    tint: Option<u32>,
    blend: BlendMode,
) {
    let (sx, sy, sw, sh) = source;
    let ScreenQuad {
        left,
        top,
        width,
        height,
        flip_x,
        rotation_degrees,
    } = quad;
    if flip_x || rotation_degrees.abs() > f32::EPSILON {
        texture.blit_rotated_linear_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            left + width / 2.0,
            top + height / 2.0,
            width,
            height,
            rotation_degrees,
            opacity,
            tint,
            blend,
            flip_x,
        );
    } else {
        texture.blit_with_opacity_tint_blend(
            frame, sx, sy, sw, sh, left, top, width, height, opacity, tint, blend,
        );
    }
}

/// Draws `source` = (x, y, w, h) in texels with its top-left at (x, y) and size (dw, dh) in logical
/// pixels. A zero size, a non-finite coordinate or an empty source draws nothing.
#[allow(clippy::too_many_arguments)]
pub fn draw_sprite(
    frame: &mut Frame,
    texture: &Texture,
    source: (usize, usize, usize, usize),
    x: f32,
    y: f32,
    dw: f32,
    dh: f32,
    style: SpriteStyle,
) {
    let (sx, sy, sw, sh) = source;
    if sw == 0
        || sh == 0
        || !x.is_finite()
        || !y.is_finite()
        || !dw.is_finite()
        || !dh.is_finite()
        || dw == 0.0
        || dh == 0.0
        || !style.rotation_degrees.is_finite()
        || sx.saturating_add(sw) > texture.width
        || sy.saturating_add(sh) > texture.height
    {
        return;
    }
    let quad = screen_quad(x, y, dw, dh, style.rotation_degrees);
    draw_quad(
        frame,
        texture,
        source,
        quad,
        style.opacity,
        style.tint,
        style.blend,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_tint_is_identity_and_channels_round_and_clamp() {
        assert_eq!(tint_from_unit_rgb(1.0, 1.0, 1.0), None);
        assert_eq!(tint_from_unit_rgb(0.0, 0.5, 2.0), Some(0xFF00_80FF));
        assert_eq!(tint_from_unit_rgb(-3.0, f32::NAN, 0.25), Some(0xFF00_0040));
    }

    #[test]
    fn empty_or_non_finite_geometry_draws_nothing() {
        let texture = Texture::solid(2, 2, 0xFFFF_0000);
        let mut pixels = vec![0u32; 8 * 8];
        let mut frame = Frame::new(&mut pixels, 8, 8);
        draw_sprite(
            &mut frame,
            &texture,
            (0, 0, 0, 2),
            0.0,
            0.0,
            2.0,
            2.0,
            SpriteStyle::default(),
        );
        draw_sprite(
            &mut frame,
            &texture,
            (0, 0, 2, 2),
            f32::NAN,
            0.0,
            2.0,
            2.0,
            SpriteStyle::default(),
        );
        draw_sprite(
            &mut frame,
            &texture,
            (0, 0, 2, 2),
            0.0,
            0.0,
            0.0,
            2.0,
            SpriteStyle::default(),
        );
        draw_sprite(
            &mut frame,
            &texture,
            (1, 1, 2, 2),
            0.0,
            0.0,
            2.0,
            2.0,
            SpriteStyle::default(),
        );
        assert!(pixels.iter().all(|p| *p == 0));
    }
}
