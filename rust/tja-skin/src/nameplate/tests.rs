use super::*;
#[test]
fn default_profile_ships_with_the_free_beginner_nameplate() {
    // OpenTaiko's new save: the free "Beginner" nameplate (key 0, type 0,
    // rarity Common), dan 新人 with a Clear ring, and NamePlateConfig's name.
    assert_eq!(DEFAULT_PLAYER_PROFILE, ["初心者", "新人", "プレイヤー1"]);
    let profile = NameplateProfile::default();
    assert_eq!(
        (
            profile.title_type,
            profile.title_rarity,
            profile.title_id.as_str()
        ),
        (0, 1, "0")
    );
    assert_eq!((profile.dan_grade, profile.dan_gold), (0, false));
}

#[test]
fn open_world_rarity_stars_and_badge_draw_when_the_profile_asks() {
    let Some(reference) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR") else {
        eprintln!("skipped: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let root = std::path::PathBuf::from(reference).join("System/Open-World Memories");
    if !root
        .join("Modules/ROActivities/nameplate/Textures/Stars/1/0.png")
        .is_file()
    {
        return; // the comparison skin is not staged in this checkout
    }
    let skin = NameplateSkin::load(&root, &SkinConfig::load(&root).unwrap());
    let painted = |profile: &NameplateProfile| {
        let mut pixels = vec![0u32; 400 * 120];
        skin.draw_profile_at(
            &mut Frame::new(&mut pixels, 400, 120),
            1.0,
            10.0,
            10.0,
            None,
            profile,
            1.0,
            0.0,
        );
        pixels.iter().filter(|pixel| **pixel != 0).count()
    };
    let common = NameplateProfile {
        title_rarity: 1,
        ..Default::default()
    };
    let rare = NameplateProfile {
        title_rarity: 4,
        ..Default::default()
    };
    assert!(
        painted(&rare) > painted(&common),
        "rarity stars must paint the plate"
    );
    let achievement = NameplateProfile {
        title_id: "11".into(),
        ..Default::default()
    };
    assert!(
        painted(&achievement) > painted(&common),
        "an achievement badge must paint the plate"
    );
}
#[test]
fn pocket_simple_keeps_its_plate_background_in_all_four_profile_states() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let skin = NameplateSkin::load(&root, &SkinConfig::load(&root).unwrap());
    for (title, dan) in [("H", "H"), ("H", ""), ("", "H"), ("", "")] {
        let mut pixels = vec![0; 250 * 80];
        skin.draw_profile(
            &mut Frame::new(&mut pixels, 250, 80),
            1.0,
            5.0,
            5.0,
            None,
            &[title.into(), dan.into(), "H".into()],
        );
        // The plate is painted (opaque) over the 215x47 row; V20's paper inner band is not pure white.
        assert!(
            pixels.iter().filter(|p| (**p >> 24) != 0).count() > 5000,
            "plate base must not disappear with title={title:?} dan={dan:?}"
        );
    }
}
#[test]
fn optional_title_and_dan_select_the_source_text_and_plate_layouts() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !root.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let mut skin = NameplateSkin::load(&root, &SkinConfig::load(&root).unwrap());
    skin.title_offset = (50.0, 80.0);
    skin.dan_offset = (150.0, 80.0);
    skin.name_offset = (250.0, 80.0);
    skin.name_with_title = ((350.0, 80.0), 18.0, 120.0);
    skin.name_normal = ((450.0, 130.0), 22.0, 160.0);
    let mut font = GlyphFont::from_file(&root.join("Fonts/NotoSansJP-Medium.ttf")).unwrap();
    for (title, dan, expected) in [
        ("H", "H", [true, true, true, false, false]),
        ("H", "", [true, false, false, true, false]),
        ("", "H", [true, false, false, true, false]),
        ("", "", [false, false, false, false, true]),
    ] {
        let profile = NameplateProfile {
            title: title.into(),
            dan: dan.into(),
            name: "H".into(),
            ..NameplateProfile::default()
        };
        for gs in [1.0, 0.75] {
            let mut pixels = vec![0; 500 * 180];
            skin.draw_profile_titles(
                &mut Frame::new(&mut pixels, 500, 180),
                gs,
                0.0,
                0.0,
                &mut font,
                &profile,
            );
            for (i, (x, y)) in [(50, 80), (150, 80), (250, 80), (350, 80), (450, 130)]
                .into_iter()
                .enumerate()
            {
                let top = ((y - 40) as f32 * gs) as usize;
                let bottom = (y as f32 * gs) as usize;
                let left = ((x - 30) as f32 * gs) as usize;
                let right = ((x + 30) as f32 * gs) as usize;
                assert_eq!(
                    (top..bottom).any(|y| pixels[y * 500 + left..y * 500 + right]
                        .iter()
                        .any(|p| p >> 24 != 0)),
                    expected[i],
                    "title={title:?} dan={dan:?} gs={gs} region={i}"
                );
            }
        }
    }
    // With text disabled, assert the upper plate and lower dan base independently.
    skin.legacy_sheet = None;
    skin.base = Some(Texture::solid(1, 1, 0xFF0000FF));
    skin.player = None;
    skin.title_plate = Some(Texture::solid(1, 1, 0xFFFFFFFF));
    skin.title_plate_offset = (7.0, 0.0);
    skin.dan_title = Some(Texture::solid(1, 1, 0xFFFF0000));
    skin.dan_gradation = [None, None, None];
    skin.dan_base = Some(Texture::solid(1, 1, 0xFF00FF00));
    for (title, dan, base, upper) in [
        ("H", "H", 0xFF00FF00, 0xFFFFFFFF),
        ("H", "", 0xFF0000FF, 0xFFFFFFFF),
        ("", "H", 0xFF0000FF, 0xFFFF0000),
        ("", "", 0xFF0000FF, 0),
    ] {
        let mut pixels = vec![0; 20];
        skin.draw_profile(
            &mut Frame::new(&mut pixels, 20, 1),
            1.0,
            0.0,
            0.0,
            None,
            &[title.into(), dan.into(), "H".into()],
        );
        assert_eq!(pixels[0], base);
        assert_eq!(pixels[7], upper);
    }
}

#[test]
fn current_module_uses_its_own_json_layout_without_foreign_resolution() {
    let root = std::env::temp_dir().join(format!(
        "tja-nameplate-json-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let skin = root.join("skin");
    let module = skin.clone();
    std::fs::create_dir_all(module.join("Modules/NamePlate/Textures")).unwrap();
    std::fs::create_dir_all(&skin).unwrap();
    std::fs::write(module.join("SkinConfig.ini"), "Resolution=1920,1080\n").unwrap();
    std::fs::write(
        skin.join("SkinConfig.ini"),
        "Resolution=1280,720\nNamePlate_Name_Offset_Full=1,2\n",
    )
    .unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko/Modules/NamePlate/Textures/Base.png");
    if !source.is_file() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    std::fs::copy(source, module.join("Modules/NamePlate/Textures/Base.png")).unwrap();
    // Open-World Memories' Lua module layout (Config.json).
    let json = r#"{"font_name_full":{"size":18,"maxsize":180},
        "font_name_normal":{"size":22,"maxsize":240},"font_name_withtitle":{"size":18,"maxsize":240},
        "text_name_normal":{"offset_x":195,"offset_y":53},"text_name_withtitle":{"offset_x":199,"offset_y":68},
        "font_title":{"size":16,"maxsize":240},"font_dan":{"size":18,"maxsize":100},
        "text_name_full":{"offset_x":226,"offset_y":68},
        "text_title":{"offset_x":186,"offset_y":35},"text_dan":{"offset_x":103,"offset_y":68},
        "title_plate":{"offset_x":-3,"offset_y":-3}}"#;
    std::fs::write(module.join("Modules/NamePlate/Config.json"), json).unwrap();
    for resolution in ["1920,1080", "1280,720"] {
        std::fs::write(
            skin.join("SkinConfig.ini"),
            format!("Resolution={resolution}\nNamePlate_Name_Offset_Full=1,2\n"),
        )
        .unwrap();
        let scale = 1.0;
        let config = SkinConfig::load(&skin).unwrap();
        let plate = NameplateSkin::load(&skin, &config);
        assert_eq!(
            plate.name_offset,
            (226.0 * scale, 68.0 * scale),
            "Lua Config.json is authoritative over legacy INI offsets"
        );
        assert_eq!(plate.title_offset, (186.0 * scale, 35.0 * scale));
        assert_eq!(plate.dan_offset, (103.0 * scale, 68.0 * scale));
        assert_eq!(plate.name_font_size, 18.0 * scale);
        assert_eq!(
            plate.name_normal,
            ((195.0 * scale, 53.0 * scale), 22.0 * scale, 240.0 * scale)
        );
        assert_eq!(
            plate.name_with_title,
            ((199.0 * scale, 68.0 * scale), 18.0 * scale, 240.0 * scale)
        );
        assert_eq!(
            plate.text_widths,
            [240.0 * scale, 100.0 * scale, 180.0 * scale]
        );
        assert_eq!(plate.title_plate_offset, (-3.0 * scale, -3.0 * scale));
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn nameplate_text_matches_source_point_conversion_outline_and_horizontal_fit() {
    // Fresh profiles have an empty title and dan; install the classic
    // three-line plate explicitly for this comparison.
    crate::set_player_profile(["初心者".into(), "新人".into(), "ぽけっと".into()]);
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let config = SkinConfig::load(&root).unwrap();
    let skin = NameplateSkin::load(&root, &config);
    let path = root.join("Fonts/DF-MaruGothic-Pro-5.otf");
    let mut font = GlyphFont::from_file(&path).unwrap();
    // Each line on its own, with the plate's own offsets/sizes, must have
    // its ink centred on the layout offset (the module's centre anchor).
    let cases = [
        (
            "初心者",
            skin.title_offset,
            skin.title_font_size,
            skin.text_widths[0],
            0xFF00_0000,
            0.0,
        ),
        (
            "新人",
            skin.dan_offset,
            skin.dan_font_size,
            skin.text_widths[1],
            0xFFFF_FFFF,
            skin.text_outline_scale,
        ),
        (
            "ぽけっと",
            skin.name_with_title.0,
            skin.name_with_title.1,
            skin.name_with_title.2,
            0xFFFF_FFFF,
            skin.text_outline_scale,
        ),
    ];
    for (text, (x, y), points, width, fill, outline_scale) in cases {
        let mut pixels = vec![0; 400 * 100];
        crate::fonts::draw_panel_text(
            &mut font,
            &mut Frame::new(&mut pixels, 400, 100),
            text,
            (x, y),
            (0.5, 0.5),
            points,
            width,
            (fill, 0xFF00_0000),
            outline_scale,
            1.0,
        );
        let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
        let (mut min_y, mut max_y) = (f32::MAX, f32::MIN);
        for row in 0..100 {
            for column in 0..400 {
                if pixels[row * 400 + column] == 0 {
                    continue;
                }
                let (fx, fy) = (column as f32, row as f32);
                min_x = min_x.min(fx);
                max_x = max_x.max(fx);
                min_y = min_y.min(fy);
                max_y = max_y.max(fy);
            }
        }
        assert!(max_x >= min_x, "{text:?} must draw");
        let centre_x = (min_x + max_x) / 2.0;
        let centre_y = (min_y + max_y) / 2.0;
        assert!(
            (centre_x - x).abs() <= 4.0,
            "{text:?} ink centre x {centre_x} at {x}"
        );
        // A "center" anchor centres the padded box, so the ink sits half
        // the 25 px bottom padding (12.5 px) above the anchor.
        assert!(
            (centre_y - (y - 12.5)).abs() <= 4.0,
            "{text:?} ink centre y {centre_y} at {y}"
        );
    }
}

#[test]
fn legacy_dan_keeps_its_ink_unless_the_whole_bitmap_reaches_66_px() {
    // CNamePlate.cs:137-138 shrinks the whole bitmap (ink + 10 + 2 * edge px) only when it is at least 66 px
    // wide. "新人" (about 52 px) is drawn at full size; a long dan is squeezed to 66 px, not to 66 - 50 px.
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let config = SkinConfig::load(&root).unwrap();
    let skin = NameplateSkin::load(&root, &config);
    let mut font = GlyphFont::from_file(&root.join("Fonts/DF-MaruGothic-Pro-5.otf")).unwrap();
    let mut painted_width = |dan: &str| {
        let mut pixels = vec![0u32; 300 * 100];
        let profile = NameplateProfile {
            title: String::new(),
            dan: dan.into(),
            name: String::new(),
            ..NameplateProfile::default()
        };
        skin.draw_legacy_profile_titles(
            &mut Frame::new(&mut pixels, 300, 100),
            1.0,
            0.0,
            0.0,
            &mut font,
            &profile,
        );
        let columns: Vec<usize> = (0..300)
            .filter(|&x| (0..100).any(|y| pixels[y * 300 + x] != 0))
            .collect();
        match (columns.first(), columns.last()) {
            (Some(first), Some(last)) => (last - first + 1) as f32,
            _ => 0.0,
        }
    };
    let short = painted_width("新人");
    assert!(
        short > 30.0,
        "新人 must keep its full ink, painted {short} px wide"
    );
    let long = painted_width("大王様の段位認定");
    assert!(
        (55.0..=72.0).contains(&long),
        "a long dan fits the 66 px bitmap, painted {long} px wide"
    );
}

#[test]
fn empty_title_with_dan_keeps_the_dan_and_name_ink_apart() {
    // The empty-title + dan state is unreachable in 0.5.3, so it borrows the
    // title-present geometry (CNamePlate.cs:229-243). Check the real glyph
    // extents of both bundled fonts: the name's ink must start right of the
    // dan's ink.
    for (skin, font_file) in [
        (
            "../../app/src/main/assets/skins/pocket-simple",
            "Fonts/NotoSansJP-Medium.ttf",
        ),
        (
            "../../app/src/main/assets/skins/jpn-nijiiro",
            "Fonts/DF-MaruGothic-Pro-5.otf",
        ),
    ] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(skin);
        if !root.join(font_file).is_file() {
            eprintln!("skip: bundled font is not present");
            continue;
        }
        let font = GlyphFont::from_file(&root.join(font_file)).unwrap();
        let ((name_x, name_y), max_width, points) = legacy_name_layout(false, true);
        assert_eq!((name_x, name_y), (144.0, 44.0), "{font_file}");
        assert_eq!((max_width, points), (120.0, 12), "{font_file}");
        let em = points as f32 * 96.0 / 72.0;
        let dan_ink = font.measure_text("新人", em);
        let name_ink = font.measure_text("プレイヤー1", em).min(max_width);
        let (dan_right, name_left) = (69.0 + dan_ink / 2.0, name_x - name_ink / 2.0);
        assert!(
            name_left > dan_right,
            "{font_file}: name ink left {name_left} must clear dan ink right {dan_right}"
        );
    }
    // States 0.5.3 can reach keep their original values.
    assert_eq!(legacy_name_layout(true, true), ((144.0, 44.0), 120.0, 12));
    assert_eq!(legacy_name_layout(true, false), ((121.0, 44.0), 220.0, 12));
    assert_eq!(legacy_name_layout(false, false), ((121.0, 36.0), 220.0, 15));
}

#[test]
fn legacy_nameplate_uses_original_sheet_cells_instead_of_floating_text() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let config = SkinConfig::load(&root).unwrap();
    let mut skin = NameplateSkin::load(&root, &config);
    let sheet = skin.legacy_sheet.as_ref().expect("original NamePlate.png");
    assert_eq!(sheet.width, 220);
    assert!(sheet.height >= 12 * 54);
    assert!(skin.legacy_title.is_some());
    assert_eq!(skin.base_width(), Some(220.0));
    // Android's installed shared module can have a different resolution.
    // A present legacy sheet must remain authoritative even then.
    skin.base = Some(Texture::solid(330, 81, 0xFFFF00FF));
    skin.module_scale = 1.0;
    let mut pixels = vec![0; 1280 * 720];
    skin.draw(
        &mut Frame::new(&mut pixels, 1280, 720),
        1.0,
        36.0,
        615.0,
        None,
    );
    assert!(pixels.iter().filter(|pixel| **pixel != 0).count() > 5000);
    assert_eq!(pixels[700 * 1280 + 36], 0);
    assert!(
        pixels
            .as_chunks::<1280>()
            .0
            .iter()
            .all(|row| row[260..].iter().all(|&pixel| pixel == 0)),
        "legacy sheet must win over the wider fallback module"
    );
}

#[test]
fn current_skin_can_use_its_own_330_by_972_nameplate_sheet() {
    let root = std::env::temp_dir().join(format!("tja-own-sheet-{}", std::process::id()));
    std::fs::create_dir_all(root.join("Graphics")).unwrap();
    std::fs::write(root.join("SkinConfig.ini"), "Resolution=1920,1080\n").unwrap();
    let mut pixels = vec![0u8; 330 * 972 * 4];
    for y in 0..81 {
        for x in 0..330 {
            let i = (y * 330 + x) * 4;
            pixels[i] = 255;
            pixels[i + 3] = 255;
        }
    }
    let mut encoder = png::Encoder::new(
        std::fs::File::create(root.join("Graphics/NamePlate.png")).unwrap(),
        330,
        972,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    let config = SkinConfig::load(&root).unwrap();
    assert_eq!(config.format(), crate::config::SkinFormat::Current);
    let skin = NameplateSkin::load(&root, &config);
    assert_eq!(skin.base_width(), Some(330.0));
    let mut out = vec![0; 400 * 100];
    skin.draw_profile(
        &mut Frame::new(&mut out, 400, 100),
        1.0,
        0.0,
        0.0,
        None,
        &[String::new(), String::new(), String::new()],
    );
    assert_eq!(out[80 * 400 + 329], 0xFFFF0000);
    assert_eq!(out[81 * 400 + 329], 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn missing_nameplate_images_are_not_borrowed_from_another_skin() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/akira-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the akira-nijiiro asset is not present");
        return;
    }
    let config = SkinConfig::load(&root).unwrap();
    let skin = NameplateSkin::load(&root, &config);
    assert!(
        skin.base.is_none(),
        "the neighboring OpenTaiko module must not supply missing art"
    );
    assert!(skin.player.is_none());
    assert!(skin.dan_base.is_none());
}

/// GDI+'s line placement (CPrivateFont.cs:325-331, CTexture.cs:433-435): with a dan the name
/// is centred at (144,44), and with the font the shipped 0.5.3 Config.ini names
/// (`FOT-... Std E`) its ink stays inside the white name band. The generic fallback font has a
/// larger line box, so it crosses the band - exactly as MS UI Gothic, the FontName default,
/// does on the PC.
#[test]
fn legacy_name_ink_fits_the_name_band_with_the_pc_font() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let config = SkinConfig::load(&root).unwrap();
    let skin = NameplateSkin::load(&root, &config);
    let pc_font = std::fs::read_dir(root.join("Fonts"))
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| entry.file_name().to_string_lossy().starts_with("FOT-"))
        .expect("the skin ships the font its 0.5.3 Config.ini names")
        .path();
    let mut font = GlyphFont::from_file(&pc_font).unwrap();
    // No title isolates the name row: with a dan it still uses (144,44) at 12 pt.
    let profile = NameplateProfile {
        title: String::new(),
        dan: "Run2".into(),
        name: "プレイヤー1".into(),
        ..NameplateProfile::default()
    };
    let mut pixels = vec![0u32; 300 * 100];
    skin.draw_legacy_profile_titles(
        &mut Frame::new(&mut pixels, 300, 100),
        1.0,
        0.0,
        0.0,
        &mut font,
        &profile,
    );
    // Right of the dan's 66 px box, so only the name paints.
    let rows: Vec<usize> = (0..100)
        .filter(|&y| (110..210).any(|x| pixels[y * 300 + x] != 0))
        .collect();
    let (top, bottom) = (rows[0], rows[rows.len() - 1]);
    // Row 3 of NamePlate.png is opaque only for y 3..50.
    assert!(
        bottom < 50,
        "name ink {top}..{bottom} must stay inside the name band (3..50)"
    );
}

/// Render at the device's logical-to-pixel scale: on a 2400x1080
/// landscape canvas the gameplay labels layer is drawn by `Session::render_taiko` with
/// `scale = min(width / resolution_x, height / resolution_y)` = 1.5 for jpn-nijiiro
/// (`session.rs:1311-1316`, `jni_bridge.rs:1616-1625`). Set `TJAPOCKET_NAMEPLATE_OUT` to an
/// output directory to write the images; the test does nothing otherwise.
#[test]
fn render_legacy_nameplate_states_at_device_scale() {
    let Ok(out) = std::env::var("TJAPOCKET_NAMEPLATE_OUT") else {
        return;
    };
    let out = Path::new(&out);
    std::fs::create_dir_all(out).unwrap();
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    let config = SkinConfig::load(&root).unwrap();
    let skin = NameplateSkin::load(&root, &config);
    // The runtime font is SkinFonts::load's main (fonts.rs:445-460); on this skin it is the
    // first generic fallback, NotoSansJP-Medium. The PC's configured FontName is the bundled
    // FOT-... Std E (ref-053 Config.ini), rendered for comparison.
    let mut runtime_font = crate::fonts::SkinFonts::load(&root, &config)
        .main
        .expect("a runtime font");
    let mut pc_font = std::fs::read_dir(root.join("Fonts"))
        .unwrap()
        .filter_map(Result::ok)
        .find(|entry| entry.file_name().to_string_lossy().starts_with("FOT-"))
        .map(|entry| GlyphFont::from_file(&entry.path()).unwrap())
        .expect("the skin ships the PC's font");
    let gs = 1.5;
    let (width, height) = (400usize, 120usize);
    let states = [
        ("title-dan", "初心者", "Run2"),
        ("title-only", "初心者", ""),
        ("dan-only", "", "Run2"),
        ("plain", "", ""),
    ];
    let save = |name: &str, pixels: &[u32]| {
        let mut data = Vec::with_capacity(width * height * 4);
        for pixel in pixels {
            data.extend_from_slice(&[
                (pixel >> 16) as u8,
                (pixel >> 8) as u8,
                *pixel as u8,
                (pixel >> 24) as u8,
            ]);
        }
        let file = std::fs::File::create(out.join(format!("{name}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&data)
            .unwrap();
    };
    for (font_name, font) in [("runtime", &mut runtime_font), ("pc-config", &mut pc_font)] {
        for (state, title, dan) in states {
            let profile = NameplateProfile {
                title: title.into(),
                dan: dan.into(),
                name: "プレイヤー1".into(),
                ..NameplateProfile::default()
            };
            let mut pixels = vec![0xFF20_60A0u32; width * height];
            skin.draw_profile_at(
                &mut Frame::new(&mut pixels, width, height),
                gs,
                20.0,
                30.0,
                Some(&mut *font),
                &profile,
                1.0,
                0.0,
            );
            save(&format!("host-device-scale-{font_name}-{state}"), &pixels);
        }
    }
}
