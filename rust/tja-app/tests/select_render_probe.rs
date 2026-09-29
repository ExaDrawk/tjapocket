//! Host probe: the select render must stay bounded after save attach and
//! cursor movement (the Android raster worker spun otherwise).
use std::path::Path;
use std::time::{Duration, Instant};
use tja_library::score_store::ScoreStore;

#[test]
fn select_render_terminates_with_save_attached() {
    let skin_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    let entries = vec![
        tja_app::select_session::SelectEntry {
            title: "HYPERNOVA".into(),
            genre: "ゲームバラエティ".into(),
            level: 5,
            course_index: 0,
            course: "EASY".into(),
            path: "/songs/hypernova.tja".into(),
            audio: None,
            subtitle: "test".into(),
            levels: [5, -1, -1, -1, -1],
            bpm: 272,
            maker: String::new(),
        },
        tja_app::select_session::SelectEntry {
            title: "まださいたま2000".into(),
            genre: "ナムコオリジナル".into(),
            level: 10,
            course_index: 3,
            course: "ONI".into(),
            path: "/songs/mada.tja".into(),
            audio: None,
            subtitle: String::new(),
            levels: [-1, -1, -1, 10, -1],
            bpm: 280,
            maker: String::new(),
        },
    ];
    let mut session = tja_app::select_session::SelectSession::new(&skin_dir, entries);
    let store = std::sync::Arc::new(std::sync::Mutex::new(ScoreStore::default()));
    store.lock().unwrap().record_result(
        "/songs/hypernova.tja",
        0,
        5,
        300_000,
        10,
        0,
        50,
        false,
        false,
    );
    session.attach_save(store);

    let mut pixels = vec![0u32; 960 * 540];
    let mut now_ms = 0.0f64;
    // Each frame must terminate; a busy loop shows up as a single frame
    // far exceeding the host budget even on a loaded machine.
    for frame in 0..12 {
        let start = Instant::now();
        now_ms += 16.0;
        session.render(&mut pixels, 960, 540, now_ms);
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "settled render hung at frame {frame}"
        );
    }
    session.move_cursor(1);
    for frame in 0..40 {
        let start = Instant::now();
        now_ms += 16.0;
        session.render(&mut pixels, 960, 540, now_ms);
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "post-move render hung at frame {frame}"
        );
    }
    assert_eq!(session.cursor(), 1);
}
