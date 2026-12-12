use super::*;

fn bundle_font(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts")
        .join(name)
}

fn require_bundle_font(name: &str) -> Option<PathBuf> {
    let path = bundle_font(name);
    if path.is_file() {
        Some(path)
    } else {
        eprintln!("skip: bundled font {name} is not present");
        None
    }
}

/// The baked bitmap must use `DrawGlyph`'s geometry: the ascent line is row
/// 0, the pen origin sits `margin` px in, and the ink of a Japanese glyph
/// fills the middle of that box.
#[test]
fn baked_glyph_uses_the_pc_draw_glyph_geometry() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let data = std::fs::read(&font_path).unwrap();
    let size = 40.0 * 1.3;
    let glyph = bake_glyph(&data, '挑', size, 0.0).expect("glyph bakes");
    let face = ttf_parser::Face::parse(&data, 0).unwrap();
    let upem = face.units_per_em() as f32;
    let scale = size / upem;
    let advance = face
        .glyph_hor_advance(face.glyph_index('挑').unwrap())
        .unwrap() as f32
        * scale;
    let line = (face.ascender() as f32 - face.descender() as f32) * scale;
    assert!((glyph.advance_width - advance).abs() < 0.01);
    assert_eq!(glyph.margin, 10.0);
    assert_eq!(glyph.width, advance.ceil() as usize + 20);
    assert_eq!(glyph.height, line.ceil() as usize + 10);
    let (x0, y0, x1, y1) = glyph.ink.expect("ink");
    assert!(x0 >= 10 && x1 < glyph.width - 10, "ink inside the margin");
    // 挑 rises well above the baseline: its ink top is ~1/4 into the box.
    assert!((10..30).contains(&y0), "ink top at {y0}");
    assert!(y1 < glyph.height);
    assert_eq!(glyph.coverage.len(), glyph.width * glyph.height);
    // The mask is real anti-aliased coverage, not a 1-bit stamp.
    let levels: std::collections::HashSet<u8> = glyph.coverage.iter().copied().collect();
    assert!(levels.len() > 8, "AA coverage levels: {}", levels.len());
    // The pen origin is a flat, transparent column band.
    assert!(glyph.coverage[..glyph.margin as usize]
        .iter()
        .all(|a| *a == 0));
}

/// The edge layer is the glyph's outline stroked with a round join, so it
/// reaches `radius` px past the ink and does not square off its corners.
#[test]
fn edge_layer_is_a_round_stroke_of_the_outline() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let data = std::fs::read(&font_path).unwrap();
    let size = 40.0 * 1.3;
    let radius = size * 4.0 / 30.0;
    let fill = bake_glyph(&data, 'I', size, 0.0).unwrap();
    let edge = bake_glyph(&data, 'I', size, radius).unwrap();
    let (fx0, fy0, fx1, fy1) = fill.ink.unwrap();
    let (ex0, ey0, ex1, ey1) = edge.ink.unwrap();
    assert!(
        (fx0 as f32 - ex0 as f32 - radius).abs() <= 1.5,
        "left reach"
    );
    assert!(
        (fx1 as f32 - ex1 as f32 + radius).abs() <= 1.5,
        "right reach"
    );
    assert!((fy0 as f32 - ey0 as f32 - radius).abs() <= 1.5, "top reach");
    assert!(
        (fy1 as f32 - ey1 as f32 + radius).abs() <= 1.5,
        "bottom reach"
    );
    // A round join cannot produce a solid square corner.
    let corner = edge.coverage[ey0 * edge.width + ex0];
    assert!(corner < 128, "corner coverage {corner}");
}

#[test]
fn fitted_japanese_title_keeps_the_same_visible_height() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/akira-nijiiro/Graphics/ipag.ttf");
    if !path.is_file() {
        eprintln!("skip: bundled font is not present");
        return;
    }
    let mut font = GlyphFont::from_file(&path).expect("bundled font");
    let text = "長い曲名".repeat(12);
    let render = |font: &mut GlyphFont, maximum| {
        let mut pixels = vec![0; 2048 * 96];
        font.draw_outlined_text_fitted(
            &mut Frame::new(&mut pixels, 2048, 96),
            &text,
            1024.0,
            20.0,
            28.0,
            maximum,
            0xFFFFFFFF,
            0xFF000000,
            3.0,
        );
        let visible: Vec<_> = pixels
            .iter()
            .enumerate()
            .filter(|(_, p)| **p != 0)
            .map(|(i, _)| (i % 2048, i / 2048))
            .collect();
        let xs = visible.iter().map(|&(x, _)| x);
        let ys = visible.iter().map(|&(_, y)| y);
        (
            xs.clone().min().unwrap(),
            xs.max().unwrap(),
            ys.clone().min().unwrap(),
            ys.max().unwrap(),
        )
    };
    let full = render(&mut font, 2048.0);
    let fitted = render(&mut font, 200.0);
    assert_eq!(
        (fitted.2, fitted.3),
        (full.2, full.3),
        "height and baseline must stay fixed"
    );
    assert!(
        fitted.1 - fitted.0 < 202,
        "fitted texture must stay within its horizontal limit"
    );
    assert!(full.1 - full.0 > 1000);
}

/// Diagnostic: dump the 挑/戦 fill and edge masks as
/// `[width u32][height u32][margin f32][advance f32][coverage]` so they can
/// be compared byte for byte with the PC libSkiaSharp rasterizer's bitmaps
/// (`MASK_DUMP_DIR=<dir> cargo test -p tja-render --lib dump_baked_masks --
/// --ignored`).
#[test]
#[ignore]
fn dump_baked_masks() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let data = std::fs::read(&font_path).unwrap();
    let out = std::env::var("MASK_DUMP_DIR").unwrap_or_else(|_| ".".into());
    for size in [52.0f32, 33.0, 20.0] {
        for ch in [
            '\u{6311}', '\u{6226}', '\u{3057}', '\u{307e}', '\u{3059}', '\u{304b}', '\u{ff1f}',
            '\u{30fc}', '\u{65e5}',
        ] {
            for (tag, radius) in [("fill", 0.0f32), ("edge", size * 4.0 / 30.0)] {
                let glyph = bake_glyph(&data, ch, size, radius).unwrap();
                let mut bytes = Vec::with_capacity(16 + glyph.coverage.len());
                bytes.extend_from_slice(&(glyph.width as u32).to_le_bytes());
                bytes.extend_from_slice(&(glyph.height as u32).to_le_bytes());
                bytes.extend_from_slice(&glyph.margin.to_le_bytes());
                bytes.extend_from_slice(&(glyph.advance_width).to_le_bytes());
                bytes.extend_from_slice(&glyph.coverage);
                let name = format!("rust-{:x}-{}-{tag}.bin", ch as u32, size as u32);
                std::fs::write(Path::new(&out).join(name), bytes).unwrap();
            }
        }
    }
}

/// Diagnostic: the same masks at the sizes the dan screens use (see the
/// reference rasterizer tooling).
#[test]
#[ignore]
fn dump_element_sizes() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let data = std::fs::read(&font_path).unwrap();
    let out = std::env::var("MASK_DUMP_DIR").unwrap_or_else(|_| ".".into());
    for size in [36.4f32, 46.8, 72.8, 33.8, 28.6] {
        for ch in [
            '9', '3', '4', 'R', 'P', 'G', '\u{521d}', '\u{6bb5}', 'S', 'O',
        ] {
            for (tag, radius) in [("fill", 0.0f32), ("edge", size * 4.0 / 30.0)] {
                let glyph = bake_glyph(&data, ch, size, radius).unwrap();
                let mut bytes = Vec::with_capacity(16 + glyph.coverage.len());
                bytes.extend_from_slice(&(glyph.width as u32).to_le_bytes());
                bytes.extend_from_slice(&(glyph.height as u32).to_le_bytes());
                bytes.extend_from_slice(&glyph.margin.to_le_bytes());
                bytes.extend_from_slice(&(glyph.advance_width).to_le_bytes());
                bytes.extend_from_slice(&glyph.coverage);
                let name = format!(
                    "rustsz-{:x}-{}-{tag}.bin",
                    ch as u32,
                    (size * 10.0).round() as u32
                );
                std::fs::write(Path::new(&out).join(name), bytes).unwrap();
            }
        }
    }
}

/// Rough per-glyph raster cost of the new path (fill + round stroke bake) and
/// the per-frame cost of compositing cached glyphs.
#[test]
#[ignore]
fn glyph_raster_and_composite_cost() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let data = std::fs::read(&font_path).unwrap();
    let size = 40.0 * 1.3;
    let radius = size * 4.0 / 30.0;
    let text = "挑戦しますか？";
    let glyphs: Vec<char> = text.chars().collect();
    let runs = 20;
    let start = std::time::Instant::now();
    for _ in 0..runs {
        for &ch in &glyphs {
            std::hint::black_box(bake_glyph(&data, ch, size, 0.0).unwrap());
            std::hint::black_box(bake_glyph(&data, ch, size, radius).unwrap());
        }
    }
    let bake = start.elapsed().as_secs_f64() * 1e6 / (runs * glyphs.len() * 2) as f64;
    let mut font = GlyphFont::from_file(&font_path).unwrap();
    font.prewarm_text(text, size);
    let mut pixels = vec![0u32; 1920 * 200];
    let frames = 200;
    let start = std::time::Instant::now();
    for _ in 0..frames {
        font.draw_outlined_text(
            &mut Frame::new(&mut pixels, 1920, 200),
            text,
            100.0,
            20.0,
            size,
            0xFFFF_FFFF,
            0xFF00_0000,
            radius,
        );
    }
    let frame = start.elapsed().as_secs_f64() * 1e6 / frames as f64;
    println!("glyph bake {bake:.1} us/glyph-layer, cached line draw {frame:.1} us/line");
}

#[test]
fn file_fonts_share_immutable_parse_but_keep_glyph_caches_independent() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Fonts/MPLUSRounded1c-Regular.ttf");
    if !path.is_file() {
        eprintln!("skip: bundled font is not present");
        return;
    }
    let fonts: Vec<_> = (0..3)
        .map(|_| {
            let path = path.clone();
            std::thread::spawn(move || GlyphFont::from_file(&path).unwrap())
        })
        .map(|thread| thread.join().unwrap())
        .collect();
    assert!(Arc::ptr_eq(&fonts[0].font, &fonts[1].font));
    assert!(Arc::ptr_eq(&fonts[1].font, &fonts[2].font));
    let mut first = GlyphFont::with_shared(fonts[0].font.clone(), fonts[0].data.clone());
    let mut pixels = [0; 256];
    first.draw_text(
        &mut Frame::new(&mut pixels, 16, 16),
        "A",
        0.0,
        0.0,
        12.0,
        0xFFFFFFFF,
    );
    assert!(!first.cache.is_empty());
    assert!(fonts[0].cache.is_empty());
}

#[test]
fn file_font_cache_invalidates_on_managed_revision_or_replaced_content() {
    let nonce = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("tja-font-cache-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("font.ttf");
    let marker = root.join(".tja-pocket-assets.sha256");
    let Some(regular) = require_bundle_font("MPLUSRounded1c-Regular.ttf") else {
        return;
    };
    let Some(medium) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    std::fs::write(&path, std::fs::read(&regular).unwrap()).unwrap();
    std::fs::write(&marker, "a".repeat(64)).unwrap();
    let first = GlyphFont::from_file(&path).unwrap();
    let same = GlyphFont::from_file(&path).unwrap();
    assert!(Arc::ptr_eq(&first.font, &same.font));
    let metadata = std::fs::metadata(&path).unwrap();
    std::fs::write(&marker, "b".repeat(64)).unwrap();
    let updated_revision = GlyphFont::from_file(&path).unwrap();
    assert_eq!(
        metadata.modified().unwrap(),
        std::fs::metadata(&path).unwrap().modified().unwrap()
    );
    assert!(!Arc::ptr_eq(&first.font, &updated_revision.font));
    std::fs::write(&path, std::fs::read(&medium).unwrap()).unwrap();
    let updated_file = GlyphFont::from_file(&path).unwrap();
    assert!(!Arc::ptr_eq(&updated_revision.font, &updated_file.font));
    // Only this test's two files are removed; unexpected files survive.
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(marker).unwrap();
    std::fs::remove_dir(root).unwrap();
}

#[test]
fn gpos_kern_feature_pairs_are_read_from_both_value_records() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let data = std::fs::read(&font_path).unwrap();
    let face = ttf_parser::Face::parse(&data, 0).unwrap();
    let gpos = face.tables().gpos.unwrap();
    let kern_tag = ttf_parser::Tag::from_bytes(b"kern").0;
    assert!(
        gpos.features
            .into_iter()
            .any(|feature| feature.tag.0 == kern_tag),
        "the skin font exposes a GPOS kern feature"
    );
    // PairPos of this font stores the adjustment in the first glyph's
    // record, so both records must be summed (HarfBuzz applies both).
    assert_eq!(gpos_kern_units(&data, 'A', 'V'), Some(-100));
    assert_eq!(gpos_kern_units(&data, 'V', 'A'), Some(-100));
    assert_eq!(gpos_kern_units(&data, 'L', 'T'), Some(-150));
    assert_eq!(gpos_kern_units(&data, 'Y', 'o'), Some(-110));
}

#[test]
fn size_keys_keep_sub_pixel_float_sizes() {
    for size in [20.0, 46.8, 46.83, 120.37] {
        let quantized = GlyphFont::size_px(size);
        assert!(
            (quantized - size).abs() <= 1.0 / 128.0,
            "{size} kept as {quantized}"
        );
    }
    assert_ne!(GlyphFont::size_key(46.8), GlyphFont::size_key(47.0));
    // The ink line height is OpenTaiko's line pitch (line gap excluded).
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let font = GlyphFont::from_file(&font_path).unwrap();
    assert!((font.line_height(33.0) - font.body_height(33.0)).abs() < 0.01);
}

#[test]
fn gpos_pair_kerning_tucks_latin_pairs_together() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let Some(regular_path) = require_bundle_font("MPLUSRounded1c-Regular.ttf") else {
        return;
    };
    let font = GlyphFont::from_file(&font_path).unwrap();
    let size = 40.0;
    // M PLUS Rounded 1c has no legacy `kern` table; AV is a GPOS pair.
    let kern = font.pair_kerning('A', 'V', size);
    assert!(kern < 0.0, "AV kern was {kern}");
    let separated = font.measure_text("A", size) + font.measure_text("V", size);
    assert!((font.measure_text("AV", size) - (separated + kern)).abs() < 0.01);
    // Kerning scales with the requested size like HarfBuzz's.
    assert!((font.pair_kerning('A', 'V', size * 2.0) - kern * 2.0).abs() < 0.02);
    // A font without GPOS still resolves through the legacy `kern` table.
    let no_gpos = GlyphFont::from_file(&regular_path).unwrap();
    assert!(no_gpos.measure_text("AV", size) <= separated + 0.01);
}

#[test]
fn gradient_fill_runs_from_the_top_colour_to_the_bottom_one() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let mut font = GlyphFont::from_file(&font_path).unwrap();
    let mut pixels = vec![0u32; 80 * 120];
    {
        let mut frame = Frame::new(&mut pixels, 80, 120);
        font.draw_gradient_text(&mut frame, "H", 5.0, 5.0, 80.0, 0xFFFF_0000, 0xFF00_00FF);
    }
    let rows: Vec<usize> = (0..120)
        .filter(|row| (0..80).any(|col| pixels[row * 80 + col] != 0))
        .collect();
    let first = *rows.first().unwrap();
    let last = *rows.last().unwrap();
    let top = pixels[first * 80..(first + 1) * 80]
        .iter()
        .find(|pixel| **pixel != 0)
        .copied()
        .unwrap();
    let bottom = pixels[last * 80..(last + 1) * 80]
        .iter()
        .find(|pixel| **pixel != 0)
        .copied()
        .unwrap();
    assert!(top >> 16 & 0xFF > top & 0xFF, "top is red: {top:08X}");
    assert!(
        bottom & 0xFF > bottom >> 16 & 0xFF,
        "bottom is blue: {bottom:08X}"
    );
}

#[test]
fn edge_stroke_reaches_a_round_halo_past_the_ink() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Medium.ttf") else {
        return;
    };
    let mut font = GlyphFont::from_file(&font_path).unwrap();
    let size = 60.0;
    let radius = 3.0;
    let mut filled = vec![0u32; 120 * 120];
    let mut stroked = vec![0u32; 120 * 120];
    font.draw_text(
        &mut Frame::new(&mut filled, 120, 120),
        "I",
        20.0,
        10.0,
        size,
        0xFFFFFFFF,
    );
    font.draw_outlined_text(
        &mut Frame::new(&mut stroked, 120, 120),
        "I",
        20.0,
        10.0,
        size,
        0xFFFFFFFF,
        0xFFFF0000,
        radius,
    );
    // Nothing outside the stroke's reach is painted with the edge colour.
    let halo = stroked
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            let (x, y) = (index % 120, index / 120);
            **pixel == 0xFFFF0000 && filled[y * 120 + x] == 0
        })
        .count();
    assert!(halo > 20, "round edge halo pixels: {halo}");
    // The ink itself stays white (the fill is drawn over the stroke).
    assert!(stroked.contains(&0xFFFFFFFF));
    // The stroke never reaches further than the radius away from the ink.
    for (index, pixel) in stroked.iter().enumerate() {
        if *pixel != 0xFFFF0000 {
            continue;
        }
        let (x, y) = (index % 120, index / 120);
        let near = (y.saturating_sub(6)..(y + 7).min(120))
            .any(|ny| (x.saturating_sub(6)..(x + 7).min(120)).any(|nx| filled[ny * 120 + nx] != 0));
        assert!(near, "edge pixel at ({x},{y}) escapes the stroke radius");
    }
}

#[test]
fn draws_ascii_titles() {
    let mut px = vec![0u32; 200 * 20];
    {
        let mut frame = Frame::new(&mut px, 200, 20);
        draw_text(&mut frame, "TJA 2", 2.0, 2.0, 2.0, 0xFFFFFFFF);
    }
    let lit = px.iter().filter(|&&p| p == 0xFFFFFFFF).count();
    assert!(lit > 20, "glyph pixels lit: {lit}");
}

#[test]
fn fully_transparent_text_skips_glyph_work_without_changing_pixels() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Regular.ttf") else {
        return;
    };
    let mut font = GlyphFont::from_file(&font_path).unwrap();
    let original = vec![0xFF12_3456; 64 * 24];
    let mut pixels = original.clone();
    {
        let mut frame = Frame::new(&mut pixels, 64, 24);
        frame.with_opacity(0.0, |frame| {
            font.draw_text_centered(frame, "太鼓の達人", 32.0, 2.0, 16.0, 0xFFFF_FFFF);
        });
        font.draw_text_centered(&mut frame, "太鼓の達人", 32.0, 2.0, 16.0, 0x00FF_FFFF);
    }
    assert_eq!(pixels, original);
    assert!(font.cache.is_empty());
}

#[test]
fn positive_glyph_origins_can_be_rounded_once_without_changing_pixel_positions() {
    for whole in 0..64 {
        for fraction in [0.0, 0.125, 0.49, 0.5, 0.51, 0.875] {
            let origin = whole as f32 + fraction;
            for offset in 0..32 {
                assert_eq!(
                    (origin + offset as f32).round() as i32,
                    origin.round() as i32 + offset,
                );
            }
        }
    }
}

#[test]
fn unknown_chars_are_skipped_without_panic() {
    let mut px = vec![0u32; 100 * 20];
    let mut frame = Frame::new(&mut px, 100, 20);
    draw_text(&mut frame, "日A本B", 1.0, 1.0, 2.0, 0xFFFFFFFF);
}

#[test]
fn bundled_font_draws_japanese_text() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Regular.ttf") else {
        return;
    };
    let font = GlyphFont::from_file(&font_path).unwrap();
    let mut px = vec![0u32; 500 * 100];
    let mut frame = Frame::new(&mut px, 500, 100);
    let mut font = font;
    font.draw_text_centered(
        &mut frame,
        "まださいたま2000",
        250.0,
        10.0,
        32.0,
        0xFFFFFFFF,
    );
    assert!(px.iter().any(|&pixel| pixel != 0));
}

/// Long vowels, decimal points and digits must sit on the line's shared
/// ascent line and stay inside the frame, never clipped at the top.
#[test]
fn play_options_text_keeps_long_vowels_and_decimal_points_inside_the_line() {
    let Some(font_path) = require_bundle_font("MPLUSRounded1c-Regular.ttf") else {
        return;
    };
    let mut font = GlyphFont::from_file(&font_path).unwrap();
    let size = 17.0;
    for ch in ['ー', '.', 'オ', 'ゲ', '0'] {
        let glyph = font.ensure_glyph(ch, size);
        let (ink_x0, ink_y0, ink_x1, ink_y1) = glyph.ink.expect("glyph ink");
        let margin = glyph.margin as usize;
        let width = 64;
        let height = font.line_height(size).ceil() as usize + 2 * margin;
        let mut pixels = vec![0; width * height];
        font.draw_text(
            &mut Frame::new(&mut pixels, width, height),
            &ch.to_string(),
            3.0,
            3.0,
            size,
            0xFFFFFFFF,
        );
        let rows: Vec<usize> = (0..height)
            .filter(|row| (0..width).any(|col| pixels[row * width + col] != 0))
            .collect();
        let Some(&first) = rows.first() else {
            panic!("{ch} drew nothing");
        };
        // The pen origin is 3 px in, the bitmap's own margin shifts the ink.
        assert_eq!(
            first,
            3 + ink_y0,
            "{ch} must sit on the line's shared ascent line"
        );
        assert_eq!(
            *rows.last().unwrap(),
            3 + ink_y1,
            "{ch} must not be clipped at the bottom"
        );
        let cols: Vec<usize> = (0..width)
            .filter(|col| (0..height).any(|row| pixels[row * width + col] != 0))
            .collect();
        assert_eq!(*cols.first().unwrap(), 3 + ink_x0 - margin);
        assert_eq!(*cols.last().unwrap(), 3 + ink_x1 - margin);
    }
}
