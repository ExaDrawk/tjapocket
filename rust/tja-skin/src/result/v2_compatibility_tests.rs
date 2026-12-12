#[test]
fn modern_speech_bubble_uses_six_rows_without_requiring_legacy_art() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut skin = super::ResultSkin::load(&root).unwrap();
    skin.speech_bubble = None;
    skin.result_character = None;
    skin.result_script = None;
    let colors = [
        0xff110001, 0xff220002, 0xff330003, 0xff440004, 0xff550005, 0xff660006,
    ];
    skin.speech_bubble_v2 = Some(tja_render::Texture::from_argb(
        20,
        60,
        colors.into_iter().flat_map(|color| [color; 200]).collect(),
    ));
    skin.values
        .insert("Result_Speech_Bubble_V2_X".into(), "500,500".into());
    skin.values
        .insert("Result_Speech_Bubble_V2_Y".into(), "500,500".into());
    let engine = tja_core::GameEngine::new(tja_core::TjaCourse::default(), Default::default());
    let mut result = engine.result();
    for (cleared, gauge, fc, ap, row) in [
        (false, 0., false, false, 0),
        (false, 40., false, false, 1),
        (true, 80., false, false, 2),
        (true, 100., false, false, 3),
        (true, 100., true, false, 4),
        (true, 100., true, true, 5),
    ] {
        result.cleared = cleared;
        result.gauge = gauge;
        result.full_combo = fc;
        result.all_perfect = ap;
        let mut pixels = vec![0; 1280 * 720];
        skin.draw(
            &mut tja_render::Frame::new(&mut pixels, 1280, 720),
            1.,
            &result,
            "Bubble",
            3,
            10,
            14000.,
            false,
            None,
            0,
            0,
        );
        assert_eq!(pixels[500 * 1280 + 500], colors[row], "mood {row}");
    }
}

/// CTexture.cs:414-417 and CActResultParameterPanel.cs:934 at scale 1: digit k's
/// cell spans x in [x-231+33k, x-206+33k) and y in [y-30, y+30) for the 0.5.3 score row.
#[test]
fn legacy_dan_score_cells_follow_0_5_3_centre_and_bottom_anchor() {
    let (left, top) = super::legacy_score_cell_origin(566.0, 119.0, 0, 51.0, 60.0);
    assert_eq!((left, top), (334.5, 89.0));
    let (left6, top6) = super::legacy_score_cell_origin(566.0, 119.0, 6, 51.0, 60.0);
    assert_eq!((left6, top6), (532.5, 89.0));
    // the cell's bottom edge sits at y + 30, so the glyph centre is at y
    assert_eq!(top + 60.0 / 2.0, 119.0);
}

/// Review helper, not a gate: writes the legacy dan score digits over the
/// Nijiiro dan background when TJA_DAN_SCORE_PNG names an output file.
#[test]
#[ignore = "review image: set TJA_DAN_SCORE_PNG to write it"]
fn legacy_dan_score_review_png() {
    let Ok(out) = std::env::var("TJA_DAN_SCORE_PNG") else {
        return;
    };
    let skin_name = std::env::var("TJA_DAN_SCORE_SKIN").unwrap_or_else(|_| "jpn-nijiiro".into());
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins")
        .join(skin_name);
    let skin = super::ResultSkin::load(&root).unwrap();
    let (width, height) = (1280usize, 720usize);
    let mut pixels = vec![0xFF20_2020u32; width * height];
    {
        let mut frame = tja_render::Frame::new(&mut pixels, width, height);
        if let Some(bg) = &skin.dan_background {
            bg.blit(
                &mut frame,
                0,
                0,
                bg.width,
                bg.height,
                0.0,
                0.0,
                bg.width as f32,
                bg.height as f32,
            );
        }
        let (sx, sy) = skin.pair_value("DanResult_Score", (566.0, 119.0));
        skin.draw_result_score(&mut frame, 1202820, sx, sy, 1.0);
    }
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
        .collect();
    let file = std::fs::File::create(&out).unwrap();
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&bytes)
        .unwrap();
}
