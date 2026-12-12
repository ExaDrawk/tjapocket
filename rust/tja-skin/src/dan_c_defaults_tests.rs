//! A skin that omits the Game_DanC_* / DaniSelect_* keys must get the OpenTaiko
//! CSkin.cs field initializers (OpenTaiko 0.7.0.7, Common/CSkin.cs).

use super::*;

fn skin_without_dan_c_keys(name: &str) -> std::path::PathBuf {
    let root =
        std::env::temp_dir().join(format!("tja-dan-c-defaults-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("SkinConfig.ini"), "Resolution=1280,720\n").unwrap();
    root
}

#[test]
fn dan_c_fallbacks_match_cskin_initializers() {
    let root = skin_without_dan_c_keys("fallbacks");
    let config = SkinConfig::load(&root).unwrap();
    let dan = DanCertificateExams::load(&root, &config);
    let _ = std::fs::remove_dir_all(&root);

    // CSkin.cs:7284 Game_DanC_Number_Small_Number_Offset = { 285, 38 }
    assert_eq!(dan.number_offset, (285.0, 38.0));
    // CSkin.cs:7285 Game_DanC_Exam_Offset = { 222, 27 }
    assert_eq!(dan.exam_offset, (222.0, 27.0));
    // CSkin.cs:7283 Game_DanC_Offset = { 259, 27 }
    assert_eq!(dan.dan_offset, (259.0, 27.0));
    // CSkin.cs:7296-7297 Game_DanC_DanIcon_Offset / _Offset_Mini
    assert_eq!(dan.dan_icon_offset, (44.0, 57.0));
    assert_eq!(dan.dan_icon_mini_offset, (-19.0, 11.0));
    // CSkin.cs:7299-7301 Game_DanC_Title_X / Title_Y / SubTitle
    assert_eq!(dan.song_title_x, vec![806.0, 806.0]);
    assert_eq!(dan.song_title_y, vec![257.0, 237.0]);
    assert_eq!(dan.song_subtitle, (806.0, 277.0));
    // CSkin.cs:7304-7309 Game_DanC_Title_Size / SubTitle_Size / *_MaxWidth
    assert_eq!(dan.song_title_size, 30.0);
    assert_eq!(dan.song_subtitle_size, 22.0);
    assert_eq!(dan.song_title_max_width, 710.0);
    assert_eq!(dan.song_subtitle_max_width, 710.0);
    // CSkin.cs:7294 Game_DanC_Dan_Plate = { 149, 416 }; drawn unconditionally by Dan_Cert.cs:769
    assert_eq!(dan.plate_position, Some((149.0, 416.0)));
    // CSkin.cs:6805-6806 DaniSelect_DanIconTitle_Size / _Offset (shared with select.rs)
    assert_eq!(dan.dan_icon_title_size, 18.0);
    assert_eq!(dan.dan_icon_title_offset, (0.0, 6.0));
    // CSkin.cs:7275-7276 sizes and 7287-7292 positions
    assert_eq!(dan.bar_size, (1006, 92));
    assert_eq!(dan.number_size, (48, 58));
    assert_eq!(dan.x, vec![807.0, 70.0, 70.0, 70.0]);
    assert_eq!(dan.y, vec![116.0, 292.0, 292.0, 292.0]);
    assert_eq!(dan.base_offset_x, vec![0.0, 503.0]);
    assert_eq!(dan.small_base_offset_x, vec![745.0, 410.0]);
    assert_eq!(dan.small_base_offset_y, vec![119.0, 119.0]);
    // CSkin.cs:7311-7318 padding and scales
    assert_eq!(dan.padding, 9.0);
    assert_eq!(dan.number_padding, 35.0);
    assert_eq!(dan.small_number_padding, 41.0);
    assert_eq!(dan.exam_range_padding, 49.0);
    assert_eq!(dan.number_scale, 0.92);
    assert_eq!(dan.exam_number_scale, 0.47);
    assert_eq!(dan.exam_font_size, 14.0);
    // CSkin.cs:6808-6820 DaniSelect_DanIcon_Color (the same ten colours select.rs uses)
    assert_eq!(dan.dan_icon_colors, open_taiko_dan_icon_colors());
}
