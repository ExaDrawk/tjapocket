//! Full-screen host frames (1920x1080, the device's content area) of a real
//! kusudama through the gameplay session: appearance, count, break and miss.
//!
//! Set `KUSUDAMA_OUT` to the output folder (default:
//! `app/build/verification/kusudama-pocket-full`).
use std::path::Path;

use tja_app::session::Session;
use tja_input::InputKind;

fn output(dir: &Path, name: &str, pixels: &[u32], width: u32, height: u32) {
    std::fs::create_dir_all(dir).unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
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
fn kusudama_full_screen_states() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let out = std::env::var_os("KUSUDAMA_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/build/verification/kusudama-pocket-full")
        });
    let chart = "TITLE:くす玉\nBPM:120\nCOURSE:Oni\nBALLOON:4\n#START\n1000,\n90000080,\n#END\n";
    let mut game =
        Session::new_with_skin(chart, &layout, None, None, None, 0.0, Some(&root), false).unwrap();
    // fifo_counter_ms is wall-clock time since the first draw (session.rs:3758-3765), and
    // the song-loading fade-in covers the screen for its first ~800 ms
    // (song_loading.rs:359-367). Let the host clock pass it so the shots are the playfield.
    let _ = game.render_snapshot(1920, 1080);
    std::thread::sleep(std::time::Duration::from_millis(900));
    let shot = |name: &str, game: &mut Session| {
        let mut pixels = vec![0; 1920 * 1080];
        game.render(&mut pixels, 1920, 1080);
        output(&out, name, &pixels, 1920, 1080);
    };

    game.report_played(9_600); // t = 200 ms: the first don
    game.input_event_at_millis(InputKind::DonLeft, 200);
    game.report_played(96_000); // t = 2000 ms: the kusudama head
    game.input_event_at_millis(InputKind::DonLeft, 2050);
    game.report_played(100_800); // t = 2100
    shot("count-3", &mut game);
    game.input_event_at_millis(InputKind::DonRight, 2100);
    game.report_played(105_600); // t = 2200
    shot("count-2", &mut game);
    game.report_played(124_800); // t = 2600: the bubble's entry animation is over
    shot("count-2-late", &mut game);
    game.input_event_at_millis(InputKind::DonLeft, 2600);
    game.input_event_at_millis(InputKind::DonRight, 2700);
    game.report_played(134_400); // t = 2800, the fourth hit pops it
    shot("pop-0", &mut game);
    game.report_played(139_200); // t = 2900
    shot("pop-1", &mut game);
    game.report_played(148_800); // t = 3100
    shot("pop-2", &mut game);

    let mut missed =
        Session::new_with_skin(chart, &layout, None, None, None, 0.0, Some(&root), false).unwrap();
    let _ = missed.render_snapshot(1920, 1080);
    std::thread::sleep(std::time::Duration::from_millis(900)); // past the loading fade-in
    missed.report_played(9_600);
    missed.input_event_at_millis(InputKind::DonLeft, 200);
    missed.report_played(172_800); // t = 3600: the kusudama head was not hit
    missed.report_played(182_400); // t = 3800
    shot("miss-1", &mut missed);
    missed.report_played(192_000); // t = 4000
    shot("miss-2", &mut missed);
}
