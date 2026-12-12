//! Host comparison of Pocket's glyph path against a PC OpenTaiko capture.
//!
//! Run with:
//!   cargo test -p tja-skin --test pc_font_match -- --ignored --nocapture
//!
//! The PC draws the dan-select confirm question ("挑戦しますか？") with the glyph
//! cache (`LuaGlyphText`): every character is baked once by
//! `CSkiaSharpTextRenderer.DrawGlyph` (ascent line at the bitmap's top, the pen
//! origin 10 px in, a round-join stroke for the edge layer) and drawn as a
//! `GL_LINEAR` quad over the parchment scroll. This test reproduces that exact
//! geometry with the same skin font and measures the pixels against the
//! capture, so the rasterizer and the compositing can be compared directly.

use std::path::{Path, PathBuf};

use tja_render::{font::GlyphFont, Frame};

fn bbox(mask: &[(usize, usize)]) -> Option<(usize, usize, usize, usize)> {
    let x0 = mask.iter().map(|p| p.0).min()?;
    let x1 = mask.iter().map(|p| p.0).max()?;
    let y0 = mask.iter().map(|p| p.1).min()?;
    let y1 = mask.iter().map(|p| p.1).max()?;
    Some((x0, y0, x1, y1))
}

fn rgb(pixel: u32) -> (i32, i32, i32) {
    (
        ((pixel >> 16) & 0xFF) as i32,
        ((pixel >> 8) & 0xFF) as i32,
        (pixel & 0xFF) as i32,
    )
}

const W: usize = 1920;
const H: usize = 1080;

#[test]
#[ignore]
fn pocket_confirm_text_matches_the_pc_capture() {
    let Some(comparison) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .and_then(|publish| publish.parent().map(Path::to_path_buf))
    else {
        eprintln!("skip: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let capture = comparison.join("pc-challenge.png");
    let skin = comparison.join("publish/System/Open-World Memories");
    let font_path = skin.join("Fonts/MPLUSRounded1c-Medium.ttf");
    if !capture.is_file() || !font_path.is_file() {
        eprintln!("skip: PC capture or skin font missing");
        return;
    }
    let pc = tja_skin::texture::from_file(&capture).expect("PC capture decodes");
    let paper = tja_skin::texture::from_file(
        &skin.join("Modules/Stages/dan_select/Textures/Confirm/scroll_paper.png"),
    )
    .expect("scroll paper decodes");

    // The Japanese skin locale string of the same source text.
    let text = std::fs::read_to_string(skin.join("Locales/ja/dan_select.json"))
        .ok()
        .and_then(|json| {
            json.lines()
                .find(|line| line.contains("DANSELECT_CONFIRM"))
                .and_then(|line| line.split('"').nth(3).map(str::to_owned))
        })
        .unwrap_or_else(|| "挑戦しますか？".to_string());

    let mut font = GlyphFont::from_file(&font_path).expect("skin font");
    // OpenTaiko: gfont_confirm = TEXT:CreateGlyphCached(40); the question is
    // drawn centred on the scroll at cy - paper_h/2 + title_dy + nudge.
    let points = 40.0;
    let size = points * 1.3;
    let padding = 25.0;
    let paper_w = paper.width as f32;
    let paper_h = paper.height as f32;
    let ink_width = font.measure_text(&text, size);
    let box_width = ink_width + padding * 2.0;
    let box_height = font.body_height(size).ceil() + padding;
    // No squish for this question; the pen origin is 25 px inside the token box.
    // OpenTaiko's nudge is an integer: floor((BoxHeight - ceil(LineHeight)) / 2) - 1.
    let nudge = ((box_height - font.body_height(size).ceil()) / 2.0).floor() - 1.0;
    let pen_x = W as f32 / 2.0 - box_width / 2.0 + padding;
    let ascent_line = H as f32 / 2.0 - paper_h / 2.0 + 70.0 + nudge - box_height / 2.0;
    let radius = size * 4.0 / 30.0;

    // Background: the parchment scroll at its 1:1 integer position.
    let mut background = vec![0u32; W * H];
    {
        let mut frame = Frame::new(&mut background, W, H);
        paper.blit_linear(
            &mut frame,
            0,
            0,
            paper.width,
            paper.height,
            (W as f32 - paper_w) / 2.0,
            (H as f32 - paper_h) / 2.0,
            paper_w,
            paper_h,
        );
    }
    let mut pixels = background.clone();
    {
        let mut frame = Frame::new(&mut pixels, W, H);
        font.draw_outlined_text_scaled(
            &mut frame,
            &text,
            pen_x,
            ascent_line,
            size,
            1.0,
            0xFF68_462E,
            0xC8FF_FAEC,
            radius,
        );
    }

    // Only the parchment's interior is reproduced by the background above
    // (the scroll's surroundings are stage art), so compare the question's band.
    let (band_x0, band_x1, band_y0, band_y1) = (700, 1220, 370, 470);
    let mut pc_mask = Vec::new();
    let mut pocket_mask = Vec::new();
    for y in band_y0..band_y1 {
        for x in band_x0..band_x1 {
            let index = y * W + x;
            let (pr, pg, pb) = rgb(pc.pixels[index]);
            let (br, bg, bb) = rgb(background[index]);
            if (pr - br).abs().max((pg - bg).abs()).max((pb - bb).abs()) > 2 {
                pc_mask.push((x, y));
            }
            let (mr, mg, mb) = rgb(pixels[index]);
            if (mr - br).abs().max((mg - bg).abs()).max((mb - bb).abs()) > 2 {
                pocket_mask.push((x, y));
            }
        }
    }
    let (px0, py0, px1, py1) = bbox(&pc_mask).expect("PC text pixels");
    let (qx0, qy0, qx1, qy1) = bbox(&pocket_mask).expect("Pocket text pixels");

    let pocket_set: std::collections::HashSet<(usize, usize)> =
        pocket_mask.iter().copied().collect();
    let pc_set: std::collections::HashSet<(usize, usize)> = pc_mask.iter().copied().collect();
    let intersection = pocket_set.intersection(&pc_set).count();
    let union = pocket_set.union(&pc_set).count();
    let iou = intersection as f64 / union.max(1) as f64;

    // Colour agreement over every pixel either renderer calls ink, plus over
    // the union's bounding box (background included).
    let mut exact = 0usize;
    let mut within_one = 0usize;
    for &(x, y) in pocket_set.union(&pc_set) {
        let index = y * W + x;
        let (a_r, a_g, a_b) = rgb(pixels[index]);
        let (b_r, b_g, b_b) = rgb(pc.pixels[index]);
        let delta = (a_r - b_r)
            .abs()
            .max((a_g - b_g).abs())
            .max((a_b - b_b).abs());
        if delta == 0 {
            exact += 1;
        }
        if delta <= 1 {
            within_one += 1;
        }
    }
    let mut box_exact = 0usize;
    let mut box_total = 0usize;
    let mut box_error = 0f64;
    for y in py0.saturating_sub(2)..=(py1 + 2).min(H - 1) {
        for x in px0.saturating_sub(2)..=(px1 + 2).min(W - 1) {
            let index = y * W + x;
            let (a_r, a_g, a_b) = rgb(pixels[index]);
            let (b_r, b_g, b_b) = rgb(pc.pixels[index]);
            box_total += 1;
            box_error += (a_r - b_r)
                .abs()
                .max((a_g - b_g).abs())
                .max((a_b - b_b).abs()) as f64;
            if (a_r - b_r)
                .abs()
                .max((a_g - b_g).abs())
                .max((a_b - b_b).abs())
                == 0
            {
                box_exact += 1;
            }
        }
    }

    println!("text: {text}");
    println!(
        "pc  bbox: {px0},{py0}..{px1},{py1}  ({}x{}, {} px)",
        px1 - px0 + 1,
        py1 - py0 + 1,
        pc_set.len()
    );
    println!(
        "pk  bbox: {qx0},{qy0}..{qx1},{qy1}  ({}x{}, {} px)",
        qx1 - qx0 + 1,
        qy1 - qy0 + 1,
        pocket_set.len()
    );
    println!(
        "ink IoU: {iou:.4}  pc covered {:.4}  pocket covered {:.4}",
        intersection as f64 / pc_set.len().max(1) as f64,
        intersection as f64 / pocket_set.len().max(1) as f64
    );
    println!(
        "ink colour exact {:.4}  within 1 {:.4}",
        exact as f64 / union.max(1) as f64,
        within_one as f64 / union.max(1) as f64
    );
    println!(
        "text box ({}x{}) exact {:.4}  mean |d| {:.2}",
        px1 - px0 + 1,
        py1 - py0 + 1,
        box_exact as f64 / box_total.max(1) as f64,
        box_error / box_total.max(1) as f64
    );

    assert!(
        iou >= 0.975,
        "the glyph ink must keep matching the PC (IoU {iou:.4})"
    );
    let ink_exact = exact as f64 / union.max(1) as f64;
    assert!(
        ink_exact >= 0.90,
        "the glyph render must keep matching the PC pixel for pixel (exact {ink_exact:.4})"
    );
    let box_exact = box_exact as f64 / box_total.max(1) as f64;
    assert!(
        box_exact >= 0.94,
        "the text box must keep matching the PC (exact {box_exact:.4})"
    );
}

/// The dan-select exam value is `TEXT:Create`, i.e. the whole-string texture
/// path, and the PC screen shows that path's alpha transfer: the same glyph
/// mask through [`GlyphFont::draw_string_texture_text_scaled`] must land on the
/// capture's values, while the per-glyph path stays measurably too heavy.
#[test]
#[ignore]
fn pocket_string_texture_matches_the_pc_exam_value() {
    let Some(comparison) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .and_then(|publish| publish.parent().map(Path::to_path_buf))
    else {
        eprintln!("skip: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let capture = comparison.join("pc-recapture/pc-dan-select.png");
    let font_path =
        comparison.join("publish/System/Open-World Memories/Fonts/MPLUSRounded1c-Medium.ttf");
    if !capture.is_file() || !font_path.is_file() {
        eprintln!("skip: PC capture or skin font missing");
        return;
    }
    let pc = tja_skin::texture::from_file(&capture).expect("PC capture decodes");
    let mut font = GlyphFont::from_file(&font_path).expect("skin font");
    // 28 pt, `TextSize = points * 1.3`, black with no edge stroke.
    let size = 28.0 * 1.3;
    let black = 0xFF00_0000;
    let render = |font: &mut GlyphFont, string_texture: bool| {
        let mut pixels = vec![0xFFFF_FFFFu32; 400 * 200];
        {
            let mut frame = Frame::new(&mut pixels, 400, 200);
            if string_texture {
                font.draw_string_texture_text_scaled(
                    &mut frame, "934", 100.0, 100.0, size, 1.0, black, 0, 0.0,
                );
            } else {
                font.draw_outlined_text_scaled(
                    &mut frame, "934", 100.0, 100.0, size, 1.0, black, 0, 0.0,
                );
            }
        }
        pixels
    };
    let string_pixels = render(&mut font, true);
    let glyph_pixels = render(&mut font, false);

    // Ink box and mass of a 32-bit frame within `(x0, y0)..(x1, y1)`.
    fn ink_box(
        pixels: &[u32],
        stride: usize,
        (x0, y0, x1, y1): (usize, usize, usize, usize),
    ) -> Option<(usize, usize, usize, usize, f64)> {
        let (mut bx0, mut by0, mut bx1, mut by1, mut mass) =
            (usize::MAX, usize::MAX, 0usize, 0usize, 0.0f64);
        for y in y0..y1 {
            for x in x0..x1 {
                let lum = ((pixels[y * stride + x] >> 16) & 0xFF) as f64;
                if lum < 250.0 {
                    bx0 = bx0.min(x);
                    by0 = by0.min(y);
                    bx1 = bx1.max(x);
                    by1 = by1.max(y);
                    mass += (255.0 - lum) / 255.0;
                }
            }
        }
        (mass > 0.0).then_some((bx0, by0, bx1, by1, mass))
    }

    let (sx0, sy0, sx1, sy1, string_mass) =
        ink_box(&string_pixels, 400, (0, 0, 400, 200)).expect("string ink");
    let (.., glyph_mass) = ink_box(&glyph_pixels, 400, (0, 0, 400, 200)).expect("glyph ink");
    let (px0, py0, px1, py1, pc_mass) =
        ink_box(&pc.pixels, W, (640, 660, 780, 720)).expect("PC ink");
    assert_eq!(
        (sx1 - sx0, sy1 - sy0),
        (px1 - px0, py1 - py0),
        "the string texture must keep the capture's ink box"
    );

    let mut error = 0.0;
    let mut count = 0usize;
    for y in 0..=(sy1 - sy0) {
        for x in 0..=(sx1 - sx0) {
            let ours = ((string_pixels[(sy0 + y) * 400 + sx0 + x] >> 16) & 0xFF) as i32;
            let theirs = ((pc.pixels[(py0 + y) * W + px0 + x] >> 16) & 0xFF) as i32;
            error += (ours - theirs).abs() as f64;
            count += 1;
        }
    }
    let mean = error / count.max(1) as f64;
    println!(
        "string texture: box {}x{}  mass ours {string_mass:.1} PC {pc_mass:.1}  \
         per-glyph path {glyph_mass:.1}  mean |d| {mean:.2}",
        sx1 - sx0 + 1,
        sy1 - sy0 + 1
    );
    assert!(
        (string_mass / pc_mass - 1.0).abs() <= 0.04,
        "the string texture mass must match the PC ({string_mass:.1} vs {pc_mass:.1})"
    );
    assert!(
        glyph_mass > string_mass * 1.10,
        "the per-glyph path stays the heavier one ({glyph_mass:.1} vs {string_mass:.1})"
    );
    assert!(
        mean <= 10.0,
        "the string texture must match the capture (mean |d| {mean:.2})"
    );
}
