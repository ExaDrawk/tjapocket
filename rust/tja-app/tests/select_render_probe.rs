//! Host probe: the select render must stay bounded after save attach and
//! cursor movement (the Android raster worker spun otherwise).
use std::path::Path;
use std::time::{Duration, Instant};
use tja_library::score_store::ScoreStore;

/// Run explicitly in release mode to locate transition work without mixing
/// Android compositor/recording time into the CPU scene measurement.
#[test]
#[ignore]
fn profile_akira_difficulty_entry() {
    use std::sync::{Arc, Mutex};
    use tja_app::{
        difficulty_session::DifficultySession,
        select_session::{SelectEntry, SelectSession},
    };
    let skin =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/akira-nijiiro");
    let entry = SelectEntry {
        metadata: Default::default(),
        title: "cityscape".into(),
        subtitle: "Kobaryo".into(),
        genre: "ゲームミュージック".into(),
        level: 6,
        course_index: 3,
        course: "ONI".into(),
        path: "/songs/cityscape.tja".into(),
        audio: None,
        preimage: None,
        levels: [3, 4, 6, 6, -1],
        bpms: [190; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: Vec::new(),
        level_decimal: None,
        dan_tick: 0,
        dan_tick_color: Default::default(),
    };
    let stage = Arc::new(Mutex::new(SelectSession::new(&skin, vec![entry; 6])));
    let mut difficulty = DifficultySession::new_with_genre(
        &skin,
        "cityscape".into(),
        "Kobaryo".into(),
        "0\t3\n1\t4\n2\t6\n3\t6\n",
        "ゲームミュージック",
    );
    assert!(difficulty.attach_select_stage(stage.clone(), 10_000.0));
    let mut pixels = vec![0; 1280 * 720];
    for t in [0.0, 500.0, 1000.0, 1100.0, 1255.0, 1400.0, 1800.0, 2200.0] {
        let mut full = Duration::ZERO;
        let mut underlay = Duration::ZERO;
        for frame in 0..8 {
            let start = Instant::now();
            difficulty.render(&mut pixels, 1280, 720, t);
            if frame >= 3 {
                full += start.elapsed();
            }
            let start = Instant::now();
            stage.lock().unwrap().render_difficulty_underlay(
                &mut pixels,
                1280,
                720,
                10_000.0 + t,
                t,
                tja_skin::MenuCharacterCue::Loop,
                3,
            );
            if frame >= 3 {
                underlay += start.elapsed();
            }
        }
        println!(
            "entryMs={t:.0} fullMs={:.3} underlayMs={:.3}",
            full.as_secs_f64() * 200.0,
            underlay.as_secs_f64() * 200.0
        );
    }
}

#[test]
fn select_render_terminates_with_save_attached() {
    let skin_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    let entries = vec![
        tja_app::select_session::SelectEntry {
            metadata: Default::default(),
            title: "HYPERNOVA".into(),
            genre: "ゲームバラエティ".into(),
            level: 5,
            course_index: 0,
            course: "EASY".into(),
            path: "/songs/hypernova.tja".into(),
            audio: None,
            preimage: None,
            subtitle: "test".into(),
            levels: [5, -1, -1, -1, -1],
            bpms: [272; 3],
            rank_ceilings: [0; 5],
            maker: String::new(),
            dan_songs: Vec::new(),
            level_decimal: None,
            dan_tick: 0,
            dan_tick_color: Default::default(),
        },
        tja_app::select_session::SelectEntry {
            metadata: Default::default(),
            title: "まださいたま2000".into(),
            genre: "ナムコオリジナル".into(),
            level: 10,
            course_index: 3,
            course: "ONI".into(),
            path: "/songs/mada.tja".into(),
            audio: None,
            preimage: None,
            subtitle: String::new(),
            levels: [-1, -1, -1, 10, -1],
            bpms: [280; 3],
            rank_ceilings: [0; 5],
            maker: String::new(),
            dan_songs: Vec::new(),
            level_decimal: None,
            dan_tick: 0,
            dan_tick_color: Default::default(),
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
        0,
        false,
        false,
        1_000_000,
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
