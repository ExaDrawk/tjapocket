//! Deterministic previews of both bundled CActPlayOption layouts.
use std::{fs, path::PathBuf};
use tja_render::Frame;
use tja_skin::{
    play_options::{PlayOptionSkin, PlayOptions},
    DifficultyBar, DifficultySkin, SkinConfig,
};

fn main() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets");
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/build/verification/play-options-20261011");
    fs::create_dir_all(&out).unwrap();
    for (name, relative) in [
        ("nijiiro", "skins/jpn-nijiiro"),
        ("simplestyle", "open-taiko"),
    ] {
        let root = assets.join(relative);
        let config = SkinConfig::load(&root).unwrap();
        let (w, h) = config.resolution();
        let (w, h) = (w as usize, h as usize);
        let mut difficulty = DifficultySkin::load(&root).unwrap();
        difficulty.set_genre("ナムコオリジナル");
        let mut skin = PlayOptionSkin::load(&root);
        let mut options = PlayOptions::new(skin.legacy());
        assert!(options.open(0.0));
        for (frame_name, row, time) in [
            ("opening", 0, 0.0),
            ("settled", 0, 300.0),
            ("auto", if skin.legacy() { 5 } else { 8 }, 300.0),
            ("last", if skin.legacy() { 7 } else { 11 }, 300.0),
        ] {
            options.row = row;
            let mut pixels = vec![0; w * h];
            let mut frame = Frame::new(&mut pixels, w, h);
            difficulty.draw(
                &mut frame,
                1.0,
                "オプション描画確認",
                "",
                &[
                    DifficultyBar {
                        index: -2,
                        level: -1,
                        clear: 0,
                        rank: 0,
                    },
                    DifficultyBar {
                        index: -1,
                        level: -1,
                        clear: 0,
                        rank: 0,
                    },
                    DifficultyBar {
                        index: 3,
                        level: 7,
                        clear: 0,
                        rank: 0,
                    },
                ],
                1,
                2300.0,
            );
            skin.draw(&mut frame, 1.0, &options, time);
            let bytes: Vec<_> = pixels
                .iter()
                .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
                .collect();
            let mut encoder = png::Encoder::new(
                fs::File::create(out.join(format!("{name}-{frame_name}.png"))).unwrap(),
                w as u32,
                h as u32,
            );
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&bytes)
                .unwrap();
        }
    }
    println!("{}", out.display());
}
