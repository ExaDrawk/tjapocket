//! One chart-derived ceiling through indexing, gameplay, saved rank and select.
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use tja_app::{select_session::SelectEntry, SelectSession};
use tja_core::{GameEngine, GameSettings, Judge, ParseOptions};
use tja_library::{score_store::ScoreStore, SongIndex};

#[test]
fn rank_ceiling_follows_the_chart_through_gameplay_save_and_select() {
    let root = std::env::temp_dir().join(format!(
        "tja_rank_pipeline_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let chart = root.join("rank.tja");
    let text = "TITLE:Rank ceiling\nBPM:120\nCOURSE:Oni\nLEVEL:5\n#START\n111,\n#END";
    fs::write(&chart, text).unwrap();
    let report = SongIndex::scan(&root);
    let metadata = &report.records[0];
    assert_eq!(metadata.courses[0].rank_ceiling, 1_000_020);
    let song = tja_core::parse_with(text, ParseOptions::new("rank.tja")).unwrap();
    let mut engine = GameEngine::new(
        song.courses[0].clone(),
        GameSettings {
            shinuchi_mode: true,
            ..Default::default()
        },
    );
    engine.start();
    for note in &song.courses[0].notes {
        assert_eq!(engine.tap(note.time_ms, true), Some(Judge::Perfect));
    }
    let result = engine.result();
    assert_eq!(result.score, 1_000_020);
    assert_eq!(result.rank_ceiling, metadata.courses[0].rank_ceiling);
    let mut store = ScoreStore::default();
    let key = chart.to_str().unwrap();
    let record = |store: &mut ScoreStore, score, autoplay| {
        store.record_result(
            key,
            3,
            5,
            score,
            result.perfect,
            result.good,
            result.bad,
            result.mine,
            result.cleared,
            autoplay,
            result.rank_ceiling,
        )
    };
    record(&mut store, 1_000_000, false);
    assert_eq!(store.course_bests(key).unwrap()[3].unwrap().rank, 5);
    record(&mut store, result.score, false);
    assert_eq!(store.course_bests(key).unwrap()[3].unwrap().rank, 6);
    let save = root.join("scores.dat");
    store.save(&save).unwrap();
    let before = fs::read(&save).unwrap();
    record(&mut store, result.score + 100_000, true);
    store.save(&save).unwrap();
    assert_eq!(
        before,
        fs::read(&save).unwrap(),
        "autoplay cannot alter player records"
    );
    let loaded = Arc::new(Mutex::new(ScoreStore::load(&save)));
    let entry = SelectEntry {
        metadata: Default::default(),
        title: metadata.title.clone(),
        subtitle: String::new(),
        genre: String::new(),
        level: 5,
        course_index: 3,
        course: "Oni".into(),
        path: key.into(),
        audio: None,
        preimage: None,
        levels: [-1, -1, -1, 5, -1],
        bpms: metadata.bpms,
        rank_ceilings: [0, 0, 0, result.rank_ceiling, 0],
        maker: String::new(),
        dan_songs: vec![],
        level_decimal: None,
        dan_tick: 0,
        dan_tick_color: Default::default(),
    };
    let skin =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let mut select = SelectSession::new(&skin, vec![entry]);
    select.attach_save(Arc::clone(&loaded));
    let mut pixels = vec![0; 1280 * 720];
    select.render(&mut pixels, 1280, 720, 10_000.0);
    select.render(&mut pixels, 1280, 720, 11_000.0);
    assert_eq!(
        loaded.lock().unwrap().hud_counts(5).score_rank_counts,
        [0, 0, 0, 0, 0, 0, 1]
    );
    assert!(pixels.iter().any(|pixel| pixel & 0xffffff != 0));
    let output = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/build/verification/rank-ceiling-frames");
    fs::create_dir_all(&output).unwrap();
    fs::write(
        output.join("select.argb"),
        pixels
            .iter()
            .flat_map(|pixel| pixel.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let mut result_skin = tja_skin::ResultSkin::load(&skin).unwrap();
    for (name, score) in [("million", 1_000_000), ("ceiling", result.score)] {
        let mut shown = result.clone();
        shown.score = score;
        result_skin.draw(
            &mut tja_render::Frame::new(&mut pixels, 1280, 720),
            1.0,
            &shown,
            "Rank ceiling",
            3,
            5,
            14_000.0,
            false,
            None,
            0,
            0,
        );
        fs::write(
            output.join(format!("result-{name}.argb")),
            pixels
                .iter()
                .flat_map(|pixel| pixel.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
    fs::remove_file(chart).unwrap();
    fs::remove_file(save).unwrap();
    // the score store's totals sidecar, written beside the score file
    let _ = fs::remove_file(root.join("score_totals.txt"));
    fs::remove_dir(root).unwrap();
}
