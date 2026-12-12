//! Host check for the same saved-record path used by Android song select.
use std::{
    path::Path,
    sync::{Arc, Mutex},
};
use tja_app::{select_session::SelectEntry, SelectSession};
use tja_library::score_store::ScoreStore;

#[test]
fn saved_score_ranks_draw_in_nijiiro_and_simple_select() {
    let output = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/build/verification/select-score-ranks-distinct");
    std::fs::create_dir_all(&output).unwrap();
    let scores = [
        500_000, 600_000, 700_000, 800_000, 900_000, 950_000, 1_000_000,
    ];
    let mut store = ScoreStore::default();
    let rank_counts = [1, 2, 3, 10, 12, 23, 101];
    let entries = scores
        .iter()
        .enumerate()
        .map(|(tier, &score)| {
            let path = format!("/rank-fixture/{tier}.tja");
            store.record_result(&path, 3, 5, score, 100, 0, 0, 0, true, false, 1_000_000);
            for extra in 1..rank_counts[tier] {
                store.record_result(
                    &format!("/rank-fixture/{tier}-{extra}.tja"),
                    3,
                    5,
                    score,
                    100,
                    0,
                    0,
                    0,
                    true,
                    false,
                    1_000_000,
                );
            }
            SelectEntry {
                metadata: Default::default(),
                title: format!("Score Rank {}", tier + 1),
                subtitle: score.to_string(),
                genre: "ポップス".into(),
                level: 5,
                course_index: 3,
                course: "Oni".into(),
                path,
                audio: None,
                preimage: None,
                levels: [1, 2, 3, 5, -1],
                bpms: [120; 3],
                rank_ceilings: [0; 5],
                maker: String::new(),
                dan_songs: vec![],
                level_decimal: None,
                dan_tick: 0,
                dan_tick_color: Default::default(),
            }
        })
        .collect::<Vec<_>>();
    // Unranked Normal must neither enter the Oni/Ura board nor shift its rows.
    store.record_result(
        "/rank-fixture/low.tja",
        1,
        2,
        499_999,
        50,
        0,
        1,
        0,
        true,
        false,
        1_000_000,
    );
    assert_eq!(store.hud_counts(5).score_rank_counts, rank_counts);
    assert_eq!(store.hud_counts(1).score_rank_counts, [0; 7]);
    let store = Arc::new(Mutex::new(store));
    for skin in ["jpn-nijiiro", "pocket-simple"] {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins")
            .join(skin);
        let mut select = SelectSession::new(&root, entries.clone());
        select.attach_save(Arc::clone(&store));
        let mut pixels = vec![0; 1280 * 720];
        let mut rank_board = None;
        for (tier, &score) in scores.iter().enumerate().take(7) {
            // Select the fixture explicitly: a cursor walk can visit Random
            // Song and silently leave one of the seven rank rows untested.
            select.set_search_query(&format!("Score Rank {}", tier + 1));
            assert!(select.selected_detail().unwrap().starts_with(&format!(
                "Score Rank {}\n{}\n",
                tier + 1,
                score
            )));
            let epoch = 10_000.0 + tier as f64 * 2000.0;
            select.render(&mut pixels, 1280, 720, epoch);
            select.render(&mut pixels, 1280, 720, epoch + 1000.0);
            assert!(pixels.iter().any(|pixel| pixel & 0xFFFFFF != 0));
            if skin == "jpn-nijiiro" {
                // The legacy Oni/Ura board must keep the same counts while
                // the selected song and its own rank artwork change.
                let board = (224..320)
                    .flat_map(|y| pixels[y * 1280 + 30..y * 1280 + 215].iter().copied())
                    .collect::<Vec<_>>();
                if let Some(reference) = &rank_board {
                    assert!(
                        &board == reference,
                        "rank board changed at tier {}",
                        tier + 1
                    );
                } else {
                    rank_board = Some(board);
                }
            }
            std::fs::write(
                output.join(format!("{skin}-rank-{}.argb", tier + 1)),
                pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_le_bytes())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        }
    }
}
