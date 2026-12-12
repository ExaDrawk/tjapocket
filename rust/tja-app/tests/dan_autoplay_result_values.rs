//! The dan result values of a whole ReiDan autoplay, through the same session the device runs (`Session` with the
//! dan course 5 and auto on), read the way `nativeLuaResultSnapshot` reads them (`dan_host` + `dan_result_info`).
//!
//! The per-song renda (`Roll`) and bad (`JudgeBad`) counts must be the engine's own values, and the Rust result
//! reads the same `PlayResultTja`. Skipped when the OpenTaiko ReiDan chart is not present.

use std::path::{Path, PathBuf};

use tja_app::lua_result::{dan_host, dan_result_info};
use tja_app::Session;
use tja_lua::api::result_info::ResultExam;

const KIND_ROLL: i64 = 5;
const KIND_JUDGE_BAD: i64 = 3;
const LESS: i64 = 1;

/// The repository root (`rust/tja-app` -> `rust` -> the root).
fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn find_reidan() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("TJA_DAN_CHART") {
        return Some(PathBuf::from(path));
    }
    let songs = workspace().join("OpenTaiko/OpenTaiko/Songs/S1 Dan-i Dojo");
    std::fs::read_dir(songs)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("ReiDan.tja"))
        .find(|path| path.is_file())
}

/// The per-song counts of the exam tile of `kind` in `slot` order of the tiles (`songs` of a per-song tile).
fn per_song(tiles: &[ResultExam], kind: i64, occurrence: usize) -> Vec<Option<ResultExam>> {
    tiles
        .iter()
        .filter(|tile| tile.kind == kind && !tile.songs.is_empty())
        .nth(occurrence)
        .map(|tile| tile.songs.clone())
        .unwrap_or_default()
}

#[test]
fn reidan_autoplay_per_song_values_match_the_engine() {
    // a whole medley at the device's frame rate takes about 11 minutes: opt in with TJA_DAN_AUTOPLAY=1
    if std::env::var("TJA_DAN_AUTOPLAY").as_deref() != Ok("1") {
        eprintln!("skip: set TJA_DAN_AUTOPLAY=1 to play ReiDan through");
        return;
    }
    let Some(chart_path) = find_reidan() else {
        eprintln!("skip: ReiDan.tja is not present");
        return;
    };
    // the chart is Shift-JIS on disk; the device decodes it the same way (`tja_core::decode`)
    let chart: String = tja_core::decode(&std::fs::read(&chart_path).expect("ReiDan.tja reads"));
    let skin = {
        let owm = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
            .map(PathBuf::from)
            .unwrap_or_default()
            .join("System")
            .join("Open-World Memories");
        if owm.join("SkinConfig.ini").is_file() {
            owm.to_path_buf()
        } else {
            workspace().join("app/src/main/assets/skins/jpn-nijiiro")
        }
    };
    let layout_skin =
        std::fs::read_to_string(skin.join("TjaPocketGameplay.ini")).unwrap_or_default();
    let song_root = chart_path.parent().unwrap_or(Path::new("."));
    let layout = format!(
        "chart_path={}\nsong_root={}\ndebug_background_preset=Winter\ndebug_seed=0\n{layout_skin}",
        chart_path.to_string_lossy().replace('\\', "/"),
        song_root.to_string_lossy().replace('\\', "/")
    );
    let first_audio = {
        let song = tja_core::parse_with(
            &chart,
            tja_core::ParseOptions::new(&chart_path.to_string_lossy()),
        )
        .expect("ReiDan parses");
        let first = song
            .courses
            .iter()
            .find(|course| course.course.is_dan())
            .and_then(|course| course.dan_songs.first())
            .map(|s| s.file_name.clone())
            .unwrap_or_default();
        std::fs::read(song_root.join(first))
            .ok()
            .and_then(|bytes| tja_audio::decode_owned_audio(bytes).ok())
    };
    let mut session = Session::new_with_skin_course_options(
        &chart,
        &layout,
        first_audio,
        None,
        None,
        0.0,
        Some(&skin),
        true,
        Some(5),
        None,
    )
    .expect("the dan session opens");

    // step the whole song at the device's frame rate, as the render harness does, until the engine has finished
    let step = 1000.0 / 60.0;
    let mut pixels = vec![0u32; 160 * 90];
    let mut clock = 0.0;
    while !session.finished() {
        clock += step;
        assert!(
            clock < 1_200_000.0,
            "the dan autoplay did not finish within 20 min"
        );
        session.set_debug_chart_ms(Some(clock));
        session.render(&mut pixels, 160, 90);
    }

    let play = session.result();
    let (title, subtitle, _) = session.game_panel_data(0, 0);
    let host = dan_host(&title, &subtitle, false, None);
    let info = dan_result_info(&play, &host);

    eprintln!(
        "chart: {}  finished at {:.0} ms  roll_hits={}",
        chart_path.display(),
        clock,
        play.roll_hits
    );
    for (index, song) in play.dan_song_results.iter().enumerate() {
        eprintln!(
            "song {index}: roll={} perfect={} good={} bad={}",
            song.roll_hits, song.perfect, song.good, song.bad
        );
    }
    for exam in &play.dan_exam_results {
        eprintln!("exam slot={} kind={:?} individual={} song={} red={} gold={} less={} value={} status={:?}",
            exam.exam.slot, exam.exam.kind, exam.exam.individual, exam.song_index, exam.exam.red_value, exam.exam.gold_value, exam.exam.less, exam.value, exam.status);
    }
    eprintln!(
        "overall dan status: {:?}  roll_hits={}",
        play.dan_overall_status, play.roll_hits
    );

    // the Rust result (`ResultSkin`) reads `dan_exam_results` and `dan_song_results` of this same play
    let engine_roll: Vec<i64> = play
        .dan_song_results
        .iter()
        .map(|song| song.roll_hits)
        .collect();
    assert_eq!(engine_roll, vec![24, 64, 16], "the engine's per-song renda");
    assert_eq!(
        engine_roll.iter().sum::<i64>(),
        play.roll_hits,
        "the renda total is the sum of the songs"
    );

    // the Lua route: the renda tile's per-song amounts are the same counts
    let roll = per_song(&info.exams, KIND_ROLL, 0);
    let roll_lua: Vec<Option<i64>> = roll.iter().map(|s| s.as_ref().map(|e| e.amount)).collect();
    assert_eq!(
        roll_lua,
        vec![Some(24), Some(64), Some(16)],
        "the Lua renda tile's per-song amounts"
    );

    // the bad count of a "less than" per-song exam is value - amount (what was left after the bad notes)
    let bad: Vec<_> = info
        .exams
        .iter()
        .filter(|tile| tile.kind == KIND_JUDGE_BAD && tile.range == LESS && !tile.songs.is_empty())
        .collect();
    assert_eq!(bad.len(), 1, "one per-song bad exam");
    let bad_per_song: Vec<Option<i64>> = bad[0]
        .songs
        .iter()
        .map(|s| s.as_ref().map(|e| e.value - e.amount))
        .collect();
    assert_eq!(
        bad_per_song,
        vec![Some(0), Some(0), Some(0)],
        "the per-song bad counts"
    );
    eprintln!("lua renda per song: {roll_lua:?}  bad per song: {bad_per_song:?}");
}
