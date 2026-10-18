//! Repeatable host frames of menu actor states. These are outputs, not goldens.
use std::{
    fs,
    path::{Path, PathBuf},
};
use tja_render::Frame;
use tja_skin::{
    DifficultyBar, DifficultySkin, MenuCharacterCue, SelectAnimation, SelectSkin, SongBar,
    SongBarKind,
};

fn save(root: &Path, name: &str, pixels: &[u32], elapsed: f64, scene: &str) {
    let bytes: Vec<_> = pixels
        .iter()
        .flat_map(|pixel| {
            [
                (pixel >> 16) as u8,
                (pixel >> 8) as u8,
                *pixel as u8,
                (pixel >> 24) as u8,
            ]
        })
        .collect();
    let file = fs::File::create(root.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, 1280, 720);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&bytes)
        .unwrap();
    fs::write(root.join(format!("{name}.json")),format!("{{\"scene_id\":\"{scene}\",\"scene_elapsed_ms\":{elapsed},\"visual_pass\":false,\"reference_binary_equivalence_verified\":false,\"role\":\"host-output-not-golden\"}}\n")).unwrap();
}
fn main() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    let output = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/build/verification/menu-actor-v162")
        });
    fs::create_dir_all(&output).unwrap();
    let mut select = SelectSkin::load(&root).unwrap();
    let songs = [SongBar {
            favorite: false,
            box_character: "0".into(),
            metadata: Default::default(),
        kind: SongBarKind::Song,
        title: "OpenTaiko Screen Port Check".into(),
        subtitle: String::new(),
        genre: 4,
        level: 3,
        course: "ONI".into(),
        course_index: 3,
        levels: [-1, -1, -1, 3, -1],
        bpms: [120; 3],
        maker: String::new(),
        background_type: 4,
        background_color: 0xFFFFFFFF,
        bar_color: 0xFFFFFFFF,
        text_colors: (0xFFFFFFFF, 0xFF202020),
        clears: [0; 5],
        ranks: [0; 5],
    }];
    let mut pixels = vec![0; 1280 * 720];
    for ms in [0.0, 22.0, 440.0, 1012.0, 1078.0] {
        select.draw_animated(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            &songs,
            0,
            ms,
            SelectAnimation {
                menu_character: MenuCharacterCue::Loop,
                ..Default::default()
            },
        );
        save(
            &output,
            &format!("select-loop-{}", ms as i32),
            &pixels,
            ms,
            "select",
        );
    }
    let mut difficulty = DifficultySkin::load(&root).unwrap();
    difficulty.set_menu_loop_offset(8400.0);
    let bars = [
        DifficultyBar {
            index: 0,
            level: -1,
            clear: 0,
            rank: 0,
        },
        DifficultyBar {
            index: 1,
            level: -1,
            clear: 0,
            rank: 0,
        },
        DifficultyBar {
            index: 2,
            level: -1,
            clear: 0,
            rank: 0,
        },
        DifficultyBar {
            index: 3,
            level: 3,
            clear: 0,
            rank: 0,
        },
    ];
    for ms in [0.0, 440.0, 1012.0, 1935.0] {
        difficulty.draw(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            &songs[0].title,
            "",
            &bars,
            3,
            ms,
        );
        save(
            &output,
            &format!("difficulty-select-{}", ms as i32),
            &pixels,
            ms,
            "difficulty",
        );
    }
    difficulty.begin_menu_decision(2000.0);
    for ms in [2000.0, 2022.0, 2374.0, 5580.0] {
        difficulty.draw(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            &songs[0].title,
            "",
            &bars,
            3,
            ms,
        );
        save(
            &output,
            &format!("difficulty-jump-{}", ms as i32),
            &pixels,
            ms,
            "difficulty",
        );
    }
    println!(
        "Host menu state frames: {} (parity unverified)",
        output.display()
    );
}
