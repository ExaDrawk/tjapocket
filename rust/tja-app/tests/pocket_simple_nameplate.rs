//! Nameplate cases for the default skin: title/dan combinations and a long
//! profile, rendered alone so the 0.5.3 fixed centres and the plate edge can be
//! checked without the rest of a screen.
use std::path::Path;

use tja_app::select_session::{SelectEntry, SelectSession};
use tja_render::Frame;
use tja_skin::{PlayerNameplate, SkinConfig};

const PROFILES: [(&str, [&str; 3]); 5] = [
    ("np-title-dan", ["初心者", "新人", "プレイヤー1"]),
    ("np-title-only", ["初心者", "", "プレイヤー1"]),
    ("np-dan-only", ["", "新人", "プレイヤー1"]),
    ("np-plain", ["", "", "プレイヤー1"]),
    (
        "np-long",
        ["とても長い称号", "十段", "とても長いプレイヤー名0123456789"],
    ),
];

fn entry() -> SelectEntry {
    SelectEntry {
        metadata: Default::default(),
        title: "太鼓の練習".into(),
        subtitle: "ドンとカッ".into(),
        genre: "練習曲".into(),
        level: 3,
        course_index: 3,
        course: "Oni".into(),
        path: "/songs/practice.tja".into(),
        audio: None,
        preimage: None,
        levels: [1, 2, 3, 3, -1],
        bpms: [120; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: vec![],
        level_decimal: None,
        dan_tick: 0,
        dan_tick_color: Default::default(),
    }
}

fn output(name: &str, pixels: &[u32], width: usize, height: usize) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/pocket-simple");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join(format!("{name}-{width}x{height}.argb")),
        pixels
            .iter()
            .flat_map(|pixel| pixel.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        pixels
            .iter()
            .filter(|&&pixel| pixel & 0xFFFFFF != 0)
            .count()
            > pixels.len() / 2
    );
}

#[test]
fn pocket_simple_nameplate_profiles() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let config = SkinConfig::load(&root).unwrap();
    let plate = PlayerNameplate::load(&root, &config).expect("pocket-simple ships a nameplate");
    let (width, height) = (300, 90);
    for (name, values) in PROFILES {
        tja_skin::set_player_profile(values.map(String::from));
        let mut pixels = vec![0xFFEA_F3F6u32; width * height];
        plate.draw(
            &mut Frame::new(&mut pixels, width, height),
            10.0,
            10.0,
            1.0,
            0.0,
        );
        output(name, &pixels, width, height);
    }
}

/// The same five profiles on the select screen, so the plate is checked in
/// context (the profile is a process-wide value, so each render is sequential).
#[test]
fn pocket_simple_nameplate_profiles_on_select() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let mut select = SelectSession::new(&root, vec![entry()]);
    for (name, values) in PROFILES {
        tja_skin::set_player_profile(values.map(String::from));
        let mut pixels = vec![0u32; 1280 * 720];
        select.render(&mut pixels, 1280, 720, 10_000.0);
        output(&format!("sel-{name}"), &pixels, 1280, 720);
    }
}
