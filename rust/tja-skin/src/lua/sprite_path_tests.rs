use super::*;

fn texture() -> Texture {
    let pixels = (0..12u32)
        .map(|i| ((0xC0 - i * 8) << 24) | ((i * 20) << 16) | (0x30 << 8) | (255 - i * 15))
        .collect();
    Texture::from_argb(4, 3, pixels)
}

fn state(
    scale: (f32, f32),
    rotation: f32,
    opacity: f32,
    tint: Option<u32>,
    blend: BlendMode,
) -> SpriteState {
    SpriteState {
        opacity,
        scale,
        rotation,
        tint,
        blend_mode: blend,
    }
}

fn resolved(state: SpriteState, x: f32, y: f32, anchor: (f32, f32)) -> LuaSpriteDraw {
    resolve_sprite((4, 3), state, x, y, 0, 0, 4, 3, 1.0, anchor).expect("visible sprite")
}

// The blit calls exactly as the hand-written path made them before the shared mapping.
fn old_draw(frame: &mut Frame, texture: &Texture, draw: LuaSpriteDraw) {
    let (sx, sy, sw, sh) = draw.source;
    let (x, y, width, height) = draw.destination;
    if draw.flip_x || draw.rotation_degrees.abs() > f32::EPSILON {
        texture.blit_rotated_linear_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            x + width / 2.0,
            y + height / 2.0,
            width,
            height,
            draw.rotation_degrees,
            draw.opacity,
            draw.tint,
            draw.blend_mode,
            draw.flip_x,
        );
    } else {
        texture.blit_with_opacity_tint_blend(
            frame,
            sx,
            sy,
            sw,
            sh,
            x,
            y,
            width,
            height,
            draw.opacity,
            draw.tint,
            draw.blend_mode,
        );
    }
}

#[test]
fn geometry_follows_the_old_signed_size_formulas() {
    let plain = resolved(
        state((1.0, 1.0), 0.0, 1.0, None, BlendMode::Normal),
        5.0,
        6.0,
        (0.0, 0.0),
    );
    assert_eq!(plain.destination, (5.0, 6.0, 4.0, 3.0));
    assert!(!plain.flip_x);
    assert_eq!(plain.rotation_degrees, 0.0);

    let mirrored = resolved(
        state((-1.0, 1.0), 0.0, 1.0, None, BlendMode::Normal),
        5.0,
        6.0,
        (0.0, 0.0),
    );
    assert_eq!(
        mirrored.destination,
        (1.0, 6.0, 4.0, 3.0),
        "left = x + dw for dw < 0"
    );
    assert!(mirrored.flip_x);

    let vertical = resolved(
        state((1.0, -1.0), 0.0, 1.0, None, BlendMode::Normal),
        5.0,
        6.0,
        (0.0, 0.0),
    );
    assert_eq!(vertical.destination, (5.0, 3.0, 4.0, 3.0));
    assert!(vertical.flip_x, "one negative size mirrors");
    assert_eq!(
        vertical.rotation_degrees, 180.0,
        "vertical mirror is a 180-degree turn"
    );

    let turned = resolved(
        state((1.0, 1.0), 30.0, 1.0, None, BlendMode::Normal),
        5.0,
        6.0,
        (0.0, 0.0),
    );
    assert_eq!(
        turned.rotation_degrees, -30.0,
        "CTexture's counter-clockwise angle is negated for Frame"
    );
}

#[test]
fn pixels_equal_the_old_explicit_blits_for_every_kind_of_sprite() {
    let texture = texture();
    let cases = [
        state((1.0, 1.0), 0.0, 1.0, None, BlendMode::Normal),
        state((2.0, 1.5), 0.0, 0.5, Some(0xFF80_C0FF), BlendMode::Normal),
        state((1.0, 1.0), 30.0, 0.8, None, BlendMode::Add),
        state((-1.0, 1.0), 0.0, 1.0, Some(0xFFFF_9900), BlendMode::Screen),
        state((1.0, -1.0), 15.0, 0.6, None, BlendMode::Normal),
        state((2.0, 2.0), -45.0, 0.9, Some(0xFF40_4040), BlendMode::Multi),
    ];
    for (index, case) in cases.into_iter().enumerate() {
        for anchor in [(0.0, 0.0), (2.0, 1.0)] {
            let draw = resolved(case, 12.0, 10.0, anchor);
            let mut actual = vec![0xFF10_1010u32; 40 * 40];
            let mut expected = actual.clone();
            draw_resolved_sprite(&mut Frame::new(&mut actual, 40, 40), &texture, draw);
            old_draw(&mut Frame::new(&mut expected, 40, 40), &texture, draw);
            assert_eq!(actual, expected, "case {index} anchor {anchor:?}");
            assert!(
                actual.iter().any(|p| *p != 0xFF10_1010),
                "case {index} drew something"
            );
        }
    }
}
