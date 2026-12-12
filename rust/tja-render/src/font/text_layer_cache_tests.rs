use super::*;
use crate::gpu::{GpuCommand, GpuFrameRecorder};

fn font() -> Option<GlyphFont> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Medium.ttf");
    let data = std::fs::read(&path).ok()?;
    GlyphFont::from_bytes(&data).ok()
}

type SpriteRecord = (Vec<u32>, (f32, f32, f32, f32), f32);
fn sprites(font: &mut GlyphFont, x: f32, opacity: f32) -> Vec<SpriteRecord> {
    let (w, h) = (400usize, 120usize);
    let mut recorder = GpuFrameRecorder::new(w, h);
    {
        let mut frame = Frame::new_gpu(&mut recorder, 0.0, 0.0);
        frame.draw_opacity = opacity;
        font.draw_styled_text_scaled(
            &mut frame,
            "挑戦しますか?",
            x,
            20.0,
            32.0,
            1.0,
            TextFill::Solid(0xFF00_FF00),
            0,
            0.0,
        );
    }
    recorder
        .draws
        .iter()
        .map(|draw| match &draw.command {
            GpuCommand::Sprite {
                texture,
                dst,
                opacity,
                ..
            } => (
                texture.pixels.clone(),
                (dst.center_x, dst.center_y, dst.width, dst.height),
                *opacity,
            ),
            other => panic!("expected a sprite, got {other:?}"),
        })
        .collect()
}

/// The glyph pixels are cached by character, size, effect and fill: moving or fading the text records the
/// same quads with a new position or opacity and bakes nothing again.
#[test]
fn a_colored_glyph_is_reused_when_it_moves_or_fades() {
    let Some(mut font) = font() else {
        eprintln!("skip: bundled font is not present");
        return;
    };
    let first = sprites(&mut font, 12.0, 1.0);
    assert!(!first.is_empty(), "the text draws");
    let cached = font.colored_cache.len();
    assert!(cached > 0, "the first draw fills the glyph cache");
    let faint = sprites(&mut font, 12.0, 0.5);
    assert_eq!(font.colored_cache.len(), cached, "a fade bakes nothing");
    assert_eq!(first.len(), faint.len());
    for (opaque, faded) in first.iter().zip(&faint) {
        assert_eq!(opaque.0, faded.0, "the same glyph pixels");
        assert_eq!(opaque.1, faded.1, "the same geometry");
        assert!(
            (faded.2 - 0.5).abs() < 1e-6,
            "the opacity rides on the quad"
        );
    }
    let moved = sprites(&mut font, 52.0, 1.0);
    assert_eq!(font.colored_cache.len(), cached, "a move bakes nothing");
    for (at, shifted) in first.iter().zip(&moved) {
        assert_eq!(at.0, shifted.0);
        assert!(
            (at.1 .0 + 40.0 - shifted.1 .0).abs() < 1e-3,
            "the quad moved by 40"
        );
        assert_eq!(at.1 .1, shifted.1 .1);
    }
}
