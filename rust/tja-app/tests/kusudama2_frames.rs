//! Host check for the kusudama follow-up: the puchi character's kusudama
//! anchor (CActImplCharacter.cs:530-532), the 0.5 balloon fallback for note 9,
//! and pocket-simple's kusudama character motion with the touch drum drawn as
//! an annotation.
//!
//! Set `KUSUDAMA2_OUT` to write the PNGs; without it the tests only check the
//! structure they can check without a skin copy.
use std::path::{Path, PathBuf};

use tja_app::session::{LaneRenderer, Session};
use tja_input::InputKind;

fn out_dir() -> Option<PathBuf> {
    std::env::var_os("KUSUDAMA2_OUT").map(PathBuf::from)
}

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

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets")
}

fn layout_1920() -> String {
    std::fs::read_to_string(assets().join("layout/gameplay.ini")).unwrap()
}

fn copy_tree(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap().map(Result::unwrap) {
        let target = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

const CHART: &str =
    "TITLE:くす玉\nBPM:120\nCOURSE:Oni\nBALLOON:4\n#START\n1000,\n90000080,\n#END\n";

/// Drives the shared chart to the point where the kusudama has two hits left.
fn drive_to_count(root: &Path, layout: &str, played_frames: u64) -> Session {
    let mut game =
        Session::new_with_skin(CHART, layout, None, None, None, 0.0, Some(root), false).unwrap();
    let _ = game.render_snapshot(1920, 1080);
    // The song-loading fade-in covers the screen for its first ~800 ms.
    std::thread::sleep(std::time::Duration::from_millis(900));
    game.report_played(9_600);
    game.input_event_at_millis(InputKind::DonLeft, 200);
    game.report_played(96_000);
    game.input_event_at_millis(InputKind::DonLeft, 2050);
    game.report_played(100_800);
    game.input_event_at_millis(InputKind::DonRight, 2100);
    game.report_played(played_frames);
    game
}

/// The touch drum is an Android view over the game: center (960,1030), radius
/// 434.5 at 1920x1080 (pocket-simple TjaPocketGameplay.ini:22-24 x gs 1.5).
/// Blends a magenta ring (and a faint fill) into a sample frame.
fn annotate_touch_drum(pixels: &mut [u32], width: usize, height: usize, cx: f32, cy: f32, r: f32) {
    let blend = |pixel: u32, color: (u8, u8, u8), alpha: f32| {
        let mix = |a: u8, b: u8| ((a as f32) * (1.0 - alpha) + (b as f32) * alpha) as u8;
        let (b, g, rr) = ((pixel >> 24) as u8, (pixel >> 8) as u8, pixel as u8);
        let (rr, g, b) = (
            mix(rr, color.0) as u32,
            mix(g, color.1) as u32,
            mix(b, color.2) as u32,
        );
        (0xFF << 24) | (b << 16) | (g << 8) | rr
    };
    for y in 0..height {
        for x in 0..width {
            let d = (((x as f32) - cx).powi(2) + ((y as f32) - cy).powi(2)).sqrt();
            if d <= r {
                let i = y * width + x;
                pixels[i] = if d > r - 3.0 {
                    blend(pixels[i], (255, 0, 200), 0.75)
                } else {
                    blend(pixels[i], (255, 0, 200), 0.06)
                };
            }
        }
    }
}

/// CActImplCharacter.cs:530-532 draws the puchi at
/// Game_PuchiChara_KusudamaX/Y plus the kusudama motion. OWM sets
/// Game_PuchiChara_KusudamaX=515, Y=930 (GameConfig.ini:258-259). OWM ships no
/// puchi texture here (Global/PuchiChara has only "00 - None"), so a probe
/// sheet is placed in Global/PuchiChara to make the position visible.
#[test]
fn owm_puchi_kusudama_position() {
    let Some(out) = out_dir() else { return };
    let temp = std::env::temp_dir().join(format!("kusudama2-owm-{}", std::process::id()));
    let root = temp.join("System/OWM");
    copy_tree(&assets().join("open-taiko"), &root);
    let probe = temp.join("Global/PuchiChara/Probe");
    std::fs::create_dir_all(&probe).unwrap();
    std::fs::write(probe.join("PuchiConfig.txt"), "").unwrap();
    // A 2-cell 256x256 probe sheet: green with a white cross, then blue.
    let mut sheet = vec![0xFF00A000u32; 512 * 256];
    for y in 0..256 {
        for x in 0..256 {
            if (110..146).contains(&x) || (110..146).contains(&y) {
                sheet[y * 512 + x] = 0xFFFFFFFF;
            }
            sheet[y * 512 + 256 + x] = 0xFF0000C0;
        }
    }
    output(&probe, "Chara", &sheet, 512, 256);
    std::fs::write(temp.join(".tjapocket-content.ini"), "PuchiChara=Probe\n").unwrap();

    let mut game = drive_to_count(&root, &layout_1920(), 124_800);
    let mut pixels = vec![0; 1920 * 1080];
    game.render(&mut pixels, 1920, 1080);
    output(&out, "owm-puchi-count", &pixels, 1920, 1080);

    // The puchi anchor is OWM's own value plus the kusudama offset; the count
    // frame is idle (ctKusuIn finished), so the offset is 0 and the center is
    // exactly Game_PuchiChara_KusudamaX/Y in skin pixels.
    let config = std::fs::read_to_string(root.join("GameConfig.ini")).unwrap();
    assert!(config
        .lines()
        .any(|l| l.trim() == "Game_PuchiChara_KusudamaX=515,1325,215,1625,815"));
    assert!(config
        .lines()
        .any(|l| l.trim() == "Game_PuchiChara_KusudamaY=930,930,930,930,930"));
    drop(game);
    std::fs::remove_dir_all(&temp).unwrap();
}

/// A 0.5-format skin without kusudama art draws note 9 as its balloon
/// (0.5.3: CDTX.cs:5298-5299), so the count and break animation appear where
/// 0.5.3 has them (CAct演奏Drums風船.cs:147-166). The left frame keeps the old
/// empty fields from the same snapshot.
#[test]
fn legacy_balloon_fallback_frames() {
    let Some(out) = out_dir() else { return };
    for skin in ["jpn-nijiiro", "akira-nijiiro"] {
        let root = assets().join("skins").join(skin);
        let layout_path = root.join("TjaPocketGameplay.ini");
        let layout = if layout_path.is_file() {
            std::fs::read_to_string(layout_path).unwrap()
        } else {
            layout_1920()
        };
        let mut game = drive_to_count(&root, &layout, 124_800);
        let snapshot = game.render_snapshot(1920, 1080);
        let mut renderer = LaneRenderer::new(Some(&root));

        let mut before = snapshot.clone();
        {
            let scene = std::sync::Arc::make_mut(&mut before.scene);
            scene.roll_hud = None;
            scene.balloon_actor = None;
        }
        let mut before_pixels = vec![0; 1920 * 1080];
        renderer.render(&mut before_pixels, 1920, 1080, 0.0, &before);
        output(&out, &format!("{skin}-before"), &before_pixels, 1920, 1080);

        let mut after_pixels = vec![0; 1920 * 1080];
        renderer.render(&mut after_pixels, 1920, 1080, 0.0, &snapshot);
        output(&out, &format!("{skin}-after"), &after_pixels, 1920, 1080);

        // The balloon count/break art adds pixels around the balloon HUD.
        let changed = before_pixels
            .iter()
            .zip(&after_pixels)
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > 500,
            "{skin}: the balloon fallback must draw something ({changed} pixels)"
        );
        assert!(snapshot
            .scene
            .roll_hud
            .is_some_and(|h| h.kind == tja_core::NoteType::Kusudama));
        assert!(snapshot
            .scene
            .balloon_actor
            .is_some_and(|a| a.kind == tja_core::NoteType::Kusudama));
    }
}

/// pocket-simple's kusudama character over its whole motion (appear, count,
/// late count, pop, miss), with the touch drum ring drawn on top so a position
/// under it is visible.
#[test]
fn pocket_simple_character_motion_frames() {
    let Some(out) = out_dir() else { return };
    let root = assets().join("skins/pocket-simple");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game =
        Session::new_with_skin(CHART, &layout, None, None, None, 0.0, Some(&root), false).unwrap();
    let _ = game.render_snapshot(1920, 1080);
    std::thread::sleep(std::time::Duration::from_millis(900));
    let shot = |name: &str, game: &mut Session| {
        let mut pixels = vec![0; 1920 * 1080];
        game.render(&mut pixels, 1920, 1080);
        annotate_touch_drum(&mut pixels, 1920, 1080, 960.0, 1030.0, 434.5);
        output(&out, name, &pixels, 1920, 1080);
    };
    game.report_played(96_000); // t = 2000: the kusudama head
    shot("pocket-0-appear", &mut game);
    game.input_event_at_millis(InputKind::DonLeft, 2050);
    game.report_played(100_800); // t = 2100
    shot("pocket-1-hit", &mut game);
    game.input_event_at_millis(InputKind::DonRight, 2100);
    game.report_played(105_600); // t = 2200
    shot("pocket-2-hit", &mut game);
    game.report_played(124_800); // t = 2600
    shot("pocket-3-late", &mut game);
    game.input_event_at_millis(InputKind::DonLeft, 2600);
    game.input_event_at_millis(InputKind::DonRight, 2700);
    game.report_played(134_400); // t = 2800: the fourth hit pops it
    shot("pocket-4-pop", &mut game);
    game.report_played(148_800); // t = 3100
    shot("pocket-5-pop-late", &mut game);

    let mut missed =
        Session::new_with_skin(CHART, &layout, None, None, None, 0.0, Some(&root), false).unwrap();
    let _ = missed.render_snapshot(1920, 1080);
    std::thread::sleep(std::time::Duration::from_millis(900));
    missed.report_played(172_800); // t = 3600: the kusudama head was not hit
    missed.report_played(182_400); // t = 3800
    shot("pocket-6-miss", &mut missed);
}
