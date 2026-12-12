//! A skin that omits the DaniSelect_* keys must get the OpenTaiko CSkin.cs
//! field initializers, both through `SelectSkin::load` and `SelectSkin::empty`.

use super::*;

fn skin_without_dan_keys(name: &str) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "tja-dan-select-defaults-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("SkinConfig.ini"), "Resolution=1280,720\n").unwrap();
    // The select loader requires the modern song-select background; any 1x1 image will do.
    let background = root.join("Modules/Activities/song_select_core/Textures/bg1.png");
    std::fs::create_dir_all(background.parent().unwrap()).unwrap();
    let mut encoder = png::Encoder::new(std::fs::File::create(background).unwrap(), 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[0, 0, 0, 255])
        .unwrap();
    root
}

#[test]
fn dan_exam_interval_fallback_and_empty_skin_share_cskin_default() {
    // CSkin.cs:6784 DaniSelect_Exam_Interval = { 220, 0 }
    assert_eq!(DAN_EXAM_INTERVAL_DEFAULT, (220.0, 0.0));
    assert_eq!(
        SelectSkin::empty().dan_exam_interval,
        DAN_EXAM_INTERVAL_DEFAULT
    );

    let root = skin_without_dan_keys("exam-interval");
    let skin = SelectSkin::load(&root).expect("a skin without Dan keys loads");
    assert_eq!(skin.dan_exam_interval, (220.0, 0.0));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn dan_select_fallbacks_match_cskin_initializers() {
    let root = skin_without_dan_keys("fallbacks");
    let skin = SelectSkin::load(&root).expect("a skin without Dan keys loads");
    let _ = std::fs::remove_dir_all(&root);

    // CSkin.cs:6797-6800, 6802-6803 (plate block)
    assert_eq!(skin.dan_plate_position, (640.0, 10.0));
    assert_eq!(skin.dan_plate_move, (52.0, 0.0));
    assert_eq!(skin.dan_center_move, (0.0, 15.0));
    assert_eq!(skin.dan_plate_title_offset, (2.0, 36.0));
    assert_eq!(skin.dan_selected_title_offset, (0.0, -50.0));
    // CSkin.cs:6802 DaniSelect_DanPlateTitle_Size = 60 (scaled by open_taiko_text_size)
    assert_eq!(skin.dan_plate_title_size, open_taiko_text_size(60.0));
    // CSkin.cs:6772 DaniSelect_Font_DanSong_Size = 24
    assert_eq!(skin.dan_title_size, open_taiko_text_size(24.0));
    // CSkin.cs:6743 DaniSelect_DanPlate = { 173, 301 }
    assert_eq!(skin.dan_detail_plate_position, (173.0, 301.0));
    // CSkin.cs:6745-6747 gauge block / title / value
    assert_eq!(skin.dan_gauge_block_position, (291.0, 412.0));
    assert_eq!(skin.dan_gauge_title_position, (396.0, 429.0));
    assert_eq!(skin.dan_gauge_value_position, (370.0, 462.0));
    // CSkin.cs:6761-6767 level / soul / exam number spacing
    assert_eq!(skin.dan_level_interval, (10.0, 0.0));
    assert_eq!(skin.dan_soul_number_interval, (16.0, 0.0));
    assert_eq!(skin.dan_soul_number_text_width, 80.0);
    assert_eq!(skin.dan_exam_number_interval, (16.0, 0.0));
    assert_eq!(skin.dan_exam_number_text_width, 45.0);
    // CSkin.cs:6773 DaniSelect_Font_Exam_Size = 13
    assert_eq!(skin.dan_exam_size, 13.0);
    // CSkin.cs:6789-6795 DaniSelect_Challenge_Select_X / _Y / _Rect
    assert_eq!(skin.dan_challenge_x, vec![228.0, 456.0, 684.0]);
    assert_eq!(skin.dan_challenge_y, vec![0.0, 0.0, 0.0]);
    assert_eq!(
        skin.dan_challenge_rects,
        [(228, 0, 228, 720), (456, 0, 228, 720), (684, 0, 228, 720)]
    );
}

#[test]
fn empty_skin_dan_defaults_match_the_loaded_fallbacks() {
    let empty = SelectSkin::empty();
    assert_eq!(empty.dan_plate_position, DAN_PLATE_POSITION_DEFAULT);
    assert_eq!(empty.dan_plate_move, DAN_PLATE_MOVE_DEFAULT);
    assert_eq!(empty.dan_center_move, DAN_CENTER_MOVE_DEFAULT);
    assert_eq!(empty.dan_plate_title_offset, DAN_PLATE_TITLE_OFFSET_DEFAULT);
    assert_eq!(
        empty.dan_detail_plate_position,
        DAN_DETAIL_PLATE_POSITION_DEFAULT
    );
    assert_eq!(empty.dan_level_interval, DAN_LEVEL_INTERVAL_DEFAULT);
    assert_eq!(
        empty.dan_exam_number_interval,
        DAN_EXAM_NUMBER_INTERVAL_DEFAULT
    );
    assert_eq!(
        empty.dan_exam_number_text_width,
        DAN_EXAM_NUMBER_TEXT_WIDTH_DEFAULT
    );
    assert_eq!(
        empty.dan_soul_number_interval,
        DAN_SOUL_NUMBER_INTERVAL_DEFAULT
    );
    assert_eq!(
        empty.dan_soul_number_text_width,
        DAN_SOUL_NUMBER_TEXT_WIDTH_DEFAULT
    );
    assert_eq!(empty.dan_exam_size, DAN_EXAM_SIZE_DEFAULT);
    assert_eq!(
        empty.dan_gauge_block_position,
        DAN_GAUGE_BLOCK_POSITION_DEFAULT
    );
    assert_eq!(
        empty.dan_gauge_title_position,
        DAN_GAUGE_TITLE_POSITION_DEFAULT
    );
    assert_eq!(
        empty.dan_gauge_value_position,
        DAN_GAUGE_VALUE_POSITION_DEFAULT
    );
    assert_eq!(empty.dan_challenge_rects, DAN_CHALLENGE_RECTS_DEFAULT);
}
