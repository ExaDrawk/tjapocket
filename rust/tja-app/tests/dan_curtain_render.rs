//! Host frames of the dan curtain (the song-title panel before a song starts),
//! to compare the main title and subtitle positions. Set `TJA_CURTAIN_OUT` to
//! an output directory.

use std::path::Path;

use tja_app::session::{GameplayRenderer, Session};

fn write_png(path: &Path, pixels: &[u32], width: u32, height: u32) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();
}

#[test]
fn render_dan_curtain() {
    let Some(out) = std::env::var_os("TJA_CURTAIN_OUT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let chart = "TITLE:段位演奏\nBPM:120\nCOURSE:Dan\nEXAM1:g,92,100,m\nEXAM2:jb,35,16,l\n\
#START\n#NEXTSONG CITYSCAPE,Makotora,,cityscape.ogg,100,80\n11112222,\n#END\n";
    for ms in [0u64, 1000, 3000, 5000, 6200, 8000] {
        let mut game = Session::new_with_skin_course_options(
            chart,
            &layout,
            None,
            None,
            None,
            0.0,
            Some(&root),
            true,
            Some(5),
            None,
        )
        .expect("dan gameplay session");
        let mut renderer = GameplayRenderer::new(Some(&root));
        game.configure_renderer(&mut renderer);
        game.report_played(ms * 48);
        let mut snapshot = game.render_snapshot(1280, 720);
        snapshot.fifo_counter_ms = 1000.0;
        let mut pixels = vec![0u32; 1280 * 720];
        renderer.render(&mut pixels, 1280, 720, &snapshot);
        write_png(
            &out.join(format!("curtain-{ms:05}.png")),
            &pixels,
            1280,
            720,
        );
    }
}
