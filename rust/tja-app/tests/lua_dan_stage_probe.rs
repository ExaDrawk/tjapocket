//! Host-only probe of the unmodified OWM dan_select stage with a copied layout.
use std::path::PathBuf;
use tja_app::lua_dan::LuaDanScreen;
use tja_lua::api::input::Pad;

#[test]
fn lua_dan_stage_probe_renders() {
    // Diagnostic harness, not a regression check: it needs a local OpenTaiko publish folder and song
    // folder (and an output path). Without them it skips instead of failing the whole workspace test run.
    let (Some(root), Some(songs)) = (
        std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR"),
        std::env::var_os("TJAPOCKET_SONGS_DIR"),
    ) else {
        eprintln!("skipped: TJAPOCKET_PC_REFERENCE_DIR / TJAPOCKET_SONGS_DIR are not set");
        return;
    };
    let root = PathBuf::from(root);
    let songs = PathBuf::from(songs);
    let mut screen = LuaDanScreen::open(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        Some(&songs),
        "ja",
        false,
    )
    .unwrap();
    let mut pixels = vec![0u32; 960 * 540];
    for n in 0..180 {
        if n == 90 {
            screen.pad(Pad::LRED, true);
        }
        if n == 91 {
            screen.pad(Pad::LRED, false);
        }
        screen.render(&mut pixels, 960, 540, n as f64 * 33.333);
    }
    println!(
        "notices={:?} profile={}",
        screen.notices(),
        screen.profile_report()
    );
    assert!(!screen.is_crashed());
    let p = PathBuf::from(std::env::var_os("TJAPOCKET_STAGE_IMAGE").unwrap());
    let mut bmp = Vec::new();
    bmp.extend_from_slice(b"BM");
    let size = 54u32 + 960 * 540 * 4;
    bmp.extend_from_slice(&size.to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&960i32.to_le_bytes());
    bmp.extend_from_slice(&(-540i32).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&32u16.to_le_bytes());
    bmp.extend_from_slice(&[0; 24]);
    for px in pixels {
        bmp.extend_from_slice(&px.to_le_bytes());
    }
    std::fs::write(p, bmp).unwrap();
}
