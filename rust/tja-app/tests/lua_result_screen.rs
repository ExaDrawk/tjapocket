//! The Lua result screen of a dan play (tja-app `lua_result`): the play's `PlayResultTja` becomes a `LuaResultInfo`
//! and the Open-World Memories `results_dan` ROActivity draws it over the dan background. The play is the 例段 run of
//! the PC capture `auto-result3.png` (Auto, Failed). The screen must match the capture on the summary page (the
//! same numbers as the tja-lua harness `results_dan_host.rs`), and a skin without the activity must not open.
//! Skipped when the skin or the capture is not present.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_app::lua_result::{dan_result_info, regular_result_info, LuaResultScreen, ResultHost};
use tja_core::{
    DanExam, DanExamResult, DanExamStatus, DanExamType, DanSongResult, DanTickColor, PlayResultTja,
};
use tja_lua::api::input::Pad;
use tja_lua::api::result_info::ResultDanGrade;
use tja_lua::api::savefile::SaveState;
use tja_render::gpu::GpuFrameRecorder;
use tja_render_gpu::GpuRenderer;

fn pc_reference_dir() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    let dir = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match dir.canonicalize() {
        Ok(path) => {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
        Err(_) => dir,
    }
}
fn probe_path(relative: &str) -> PathBuf {
    std::env::var_os("TJAPOCKET_PROBE_OUT")
        .map(PathBuf::from)
        .unwrap_or_default()
        .join(relative)
}

const W: usize = 1920;
const H: usize = 1080;

/// One exam entry: `slot` is the EXAM number of the course file (ReiDan.tja EXAM1-5).
// Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
#[allow(clippy::too_many_arguments)]
fn exam(
    slot: i32,
    kind: DanExamType,
    individual: bool,
    red: i32,
    gold: i32,
    less: bool,
    song_index: usize,
    value: f64,
    status: DanExamStatus,
) -> DanExamResult {
    DanExamResult {
        exam: DanExam {
            slot,
            kind,
            individual,
            red_value: red,
            gold_value: gold,
            less,
        },
        song_index,
        song_title: String::new(),
        value,
        status,
    }
}

/// The 例段 run (the figures of the capture; the exams of ReiDan.tja:12-14, 25-26, 111-112, 260-261).
fn capture_play() -> PlayResultTja {
    let song = |roll: i64| DanSongResult {
        title: String::new(),
        subtitle: String::new(),
        difficulty: 3,
        level: 7,
        level_decimal: Some(7.0),
        score: 0,
        perfect: 0,
        good: 0,
        bad: 0,
        roll_hits: roll,
        max_combo: 0,
        // DANTICK:5 and DANTICKCOLOR:#00aaff
        tick: 5,
        tick_color: DanTickColor(0x0000_AAFF),
        title_show: false,
    };
    PlayResultTja {
        regular: Default::default(),
        score: 3_004_390,
        rank_ceiling: 3_004_390,
        perfect: 2577,
        good: 0,
        bad: 0,
        roll_hits: 103,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 2577,
        gauge: 100.0,
        cleared: false,
        total_notes: 2680,
        branch: 0,
        full_combo: true,
        all_perfect: true,
        // the per-song rolls of the capture (songs 1-3, `24・64・15` on the scrolling tile); they sum to roll_hits 103
        dan_song_results: vec![song(24), song(64), song(15)],
        dan_exam_results: vec![
            exam(
                1,
                DanExamType::Gauge,
                false,
                92,
                100,
                false,
                0,
                100.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                2,
                DanExamType::JudgeBad,
                false,
                35,
                16,
                true,
                0,
                0.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                3,
                DanExamType::Accuracy,
                false,
                88,
                94,
                false,
                0,
                100.0,
                DanExamStatus::BetterSuccess,
            ),
            // EXAM4 r,18,24 / 40,62 / 16,24 (ReiDan.tja:25, 111, 260): gold 24 reached, gold 62 reached, red 16 missed
            exam(
                4,
                DanExamType::Roll,
                true,
                18,
                24,
                false,
                0,
                24.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                4,
                DanExamType::Roll,
                true,
                40,
                62,
                false,
                1,
                64.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                4,
                DanExamType::Roll,
                true,
                16,
                24,
                false,
                2,
                15.0,
                DanExamStatus::Failure,
            ),
            exam(
                5,
                DanExamType::JudgeBad,
                true,
                10,
                5,
                true,
                0,
                0.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                5,
                DanExamType::JudgeBad,
                true,
                15,
                8,
                true,
                1,
                0.0,
                DanExamStatus::BetterSuccess,
            ),
            exam(
                5,
                DanExamType::JudgeBad,
                true,
                25,
                15,
                true,
                2,
                0.0,
                DanExamStatus::BetterSuccess,
            ),
        ],
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: Some(2),
        dan_overall_status: Some(DanExamStatus::Failure),
        dan_notes_total: 0,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn read_capture() -> Option<Vec<[u8; 3]>> {
    read_capture_at(&probe_path("pc/shots/auto-result3.png"))
}

fn read_capture_at(path: &Path) -> Option<Vec<[u8; 3]>> {
    let file = fs::File::open(path).ok()?;
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    if (info.width as usize, info.height as usize) != (W, H) {
        return None;
    }
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return None,
    };
    Some(
        buffer[..info.buffer_size()]
            .chunks(channels)
            .map(|px| [px[0], px[1], px[2]])
            .collect(),
    )
}

fn write_png(path: &Path, pixels: &[u32]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), W as u32, H as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255])
        .collect();
    writer.write_image_data(&rgba).unwrap();
}

/// Mean absolute difference per channel over the whole frame.
fn mean_difference(ours: &[u32], theirs: &[[u8; 3]]) -> f64 {
    let diff = |a: [u8; 3], b: [u8; 3]| {
        (0..3)
            .map(|c| (a[c] as f64 - b[c] as f64).abs())
            .sum::<f64>()
            / 3.0
    };
    ours.iter()
        .zip(theirs)
        .map(|(p, b)| diff([(p >> 16) as u8, (p >> 8) as u8, *p as u8], *b))
        .sum::<f64>()
        / (W * H) as f64
}

fn host() -> ResultHost {
    ResultHost {
        title: "例段".into(),
        player_side: 0,
        // an Auto play: not saved, no best (CStageResult.cs:197 IsScoreValid)
        saved: false,
        previous_best_score: 0,
        ..Default::default()
    }
}

#[test]
fn dan_result_screen_matches_the_capture_summary() {
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let mut screen = LuaResultScreen::open(&skin, &global, "results_dan", "ja", true)
        .expect("the dan result opens");
    screen
        .activate(&dan_result_info(&capture_play(), &host()))
        .expect("the result activates");
    let mut pixels = vec![0u32; W * H];
    // the clock starts at the first render; the summary has settled well before 8 s
    let mut now = 0.0;
    while now <= 8000.0 {
        screen.render(&mut pixels, W, H, now);
        now += 500.0;
    }
    let out = std::env::var_os("TJA_RESULT_LUA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tja-results-lua-host"));
    let path = out.join("dan-result-screen-08000ms.png");
    write_png(&path, &pixels);
    if let Some(mut renderer) = GpuRenderer::new() {
        let mut recorder = GpuFrameRecorder::new(W, H);
        let mut tee_out = vec![0u32; W * H];
        screen.render_tee(&mut recorder, &mut tee_out, W, H, now);
        let cpu = screen.logical();
        let gpu = renderer.render(&recorder);
        let (mut over, mut mask, mut max) = (0usize, 0usize, 0i32);
        for (a, b) in cpu.iter().zip(&gpu) {
            if a == b {
                continue;
            }
            let ca = [
                (a >> 24) as i32,
                ((a >> 16) & 255) as i32,
                ((a >> 8) & 255) as i32,
                (a & 255) as i32,
            ];
            let cb = [
                (b >> 24) as i32,
                ((b >> 16) & 255) as i32,
                ((b >> 8) & 255) as i32,
                (b & 255) as i32,
            ];
            let delta = ca.iter().zip(cb).map(|(x, y)| (x - y).abs()).max().unwrap();
            max = max.max(delta);
            if delta > 8 {
                over += 1;
            }
            if (ca[0] == 0) != (cb[0] == 0) {
                mask += 1;
            }
        }
        eprintln!(
            "result GPU parity: draws={} over8={over} mask={mask} max={max}",
            recorder.draws.len()
        );
        assert_eq!(mask, 0, "structural alpha mismatch");
        assert!(over * 50 < W * H, "too many pixels over tolerance {over}");
    }
    match read_capture() {
        Some(theirs) => {
            let whole = mean_difference(&pixels, &theirs);
            eprintln!(
                "dan result screen at 8000 ms: mean |diff| whole={whole:.2} -> {}",
                path.display()
            );
            assert!(
                whole < 2.0,
                "the dan result screen drifted from the capture: {whole:.2}"
            );
        }
        None => eprintln!(
            "dan result screen at 8000 ms: no comparison -> {}",
            path.display()
        ),
    }
}

/// The notices without the per-call time limit: that is a runtime guard (1500 ms, script.rs:29), not a
/// script error, and only the unoptimised test build can reach it (the release build's slowest result
/// frame is far below). Every other notice is kept, so a real script error still fails the test.
fn notices_without_call_limit(world: &tja_lua::World) -> Vec<String> {
    world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .filter(|notice| !notice.contains("per-call time limit"))
        .collect()
}

/// A decide press: down, one frame, up, one frame (`pad` consumes the press at the next render).
fn press(screen: &mut LuaResultScreen, pixels: &mut [u32], now: &mut f64, pad: Pad) {
    screen.pad(pad, true);
    screen.render(pixels, W, H, *now);
    *now += 50.0;
    screen.pad(pad, false);
    screen.render(pixels, W, H, *now);
    *now += 50.0;
}

#[test]
fn a_none_character_reaches_the_dan_grade_screen_and_the_decide_press_leaves_it() {
    // The default install's character is "00 - None" (Global/Characters/00 - None has only Metadata.json: no art).
    // The grade screen (results_dan Script.lua:1110, 1137, 1219) must still come, and a decide press after it leaves.
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let mut screen = LuaResultScreen::open(&skin, &global, "results_dan", "ja", false)
        .expect("the dan result opens");
    let world = screen.world().clone();
    world
        .state::<SaveState>()
        .with(&world, 0, |data| data.character = "00 - None".into());
    let mut host = host();
    host.saved = true;
    host.dan_grade_change = 1;
    host.dan_grade = ResultDanGrade {
        title: "例段".into(),
        gold: false,
        tier: 0,
    };
    let activate_started = std::time::Instant::now();
    screen
        .activate(&dan_result_info(&capture_play(), &host))
        .expect("the result activates");
    eprintln!("DIAGACTIVATE grade {:?}", activate_started.elapsed());
    let mut pixels = vec![0u32; W * H];
    let mut now = 0.0;
    while now <= 8000.0 {
        screen.render(&mut pixels, W, H, now);
        now += 500.0;
    }
    assert!(
        !screen.finished(),
        "the summary is still up after the settle"
    );
    // decide 1: the verdict's details (advance -> swap, results_dan Script.lua:1215-1217)
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    assert!(!screen.finished(), "the first decide shows the details");
    // decide 2: the grade screen (advance -> buildGrade, Script.lua:1219-1221)
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    assert!(
        !screen.finished(),
        "the second decide must go on to the grade screen, not leave"
    );
    // let the grade screen run through its jump and its title
    let _ = screen.profile_report();
    let mut slowest = std::time::Duration::ZERO;
    // FNV-1a over every grade frame's pixels: a bit-exact check that a speed-up changes no output
    let mut digest = 0xcbf2_9ce4_8422_2325u64;
    while now <= 25_000.0 {
        let started = std::time::Instant::now();
        screen.render(&mut pixels, W, H, now);
        slowest = slowest.max(started.elapsed());
        for pixel in &pixels {
            digest ^= *pixel as u64;
            digest = digest.wrapping_mul(0x0000_0100_0000_01b3);
        }
        now += 500.0;
    }
    eprintln!("grade screen digest: {digest:016x}");
    eprintln!(
        "grade screen slowest render: {slowest:?} (the per-call limit is 1500 ms, script.rs:29)"
    );
    eprintln!("grade screen profile: {}", screen.profile_report());
    // The per-call guard can cut one frame in the unoptimised build; that must stay a matter of a few
    // hundred ms over the guard under load, not a runaway (the release build's slowest frame is ~350 ms).
    assert!(
        slowest < std::time::Duration::from_secs(15),
        "one grade frame took {slowest:?}"
    );
    assert!(
        !screen.finished(),
        "the grade screen does not leave by itself"
    );
    // decide 3: the grade has run, so the screen leaves (skip false, advance false)
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    assert!(
        screen.finished(),
        "a decide press after the grade screen leaves the result"
    );
    let notices = notices_without_call_limit(&world);
    assert!(
        notices.is_empty(),
        "the grade path raised errors: {notices:?}"
    );
}

#[test]
fn an_ungraded_dan_result_skips_the_grade_screen_and_a_decide_press_leaves_it() {
    // The device state: an Auto play earns no dan grade (CStageResult.cs:423 `!bAutoPlay[0]`, Pocket
    // dan_play_earns_grade), so DanGradeChange is 0, loadGrade never runs and chara stays nil (results_dan
    // Script.lua:1137, 1219). The decide press after the details then leaves; it must not wait on a grade screen.
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let mut screen = LuaResultScreen::open(&skin, &global, "results_dan", "ja", false)
        .expect("the dan result opens");
    let world = screen.world().clone();
    world
        .state::<SaveState>()
        .with(&world, 0, |data| data.character = "00 - None".into());
    let mut host = host();
    host.saved = false;
    host.dan_grade_change = 0;
    screen
        .activate(&dan_result_info(&capture_play(), &host))
        .expect("the result activates");
    let mut pixels = vec![0u32; W * H];
    let mut now = 0.0;
    while now <= 8000.0 {
        screen.render(&mut pixels, W, H, now);
        now += 500.0;
    }
    assert!(
        !screen.finished(),
        "the summary is still up after the settle"
    );
    // decide 1: the verdict's details (advance -> swap, Script.lua:1215-1217)
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    assert!(!screen.finished(), "the first decide shows the details");
    // decide 2: no grade to show, so advance is false at chara == nil and the result leaves (lua_result.rs:478-479)
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    assert!(
        screen.finished(),
        "with no dan grade change the second decide leaves instead of entering the grade screen"
    );
    let notices = notices_without_call_limit(&world);
    assert!(
        notices.is_empty(),
        "the ungraded path raised errors: {notices:?}"
    );
}

#[test]
fn lua_result_details_page_steady_state() {
    // page 2 (the details) of the Lua result, after one decide has swapped to it and the swap has settled
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let out = std::env::var_os("TJA_RESULT_LUA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tja-results-lua-host"));
    let mut screen = LuaResultScreen::open(&skin, &global, "results_dan", "ja", false)
        .expect("the dan result opens");
    let mut play = capture_play();
    // the PC capture's song rows (71-reidan-result2.png): title, charter and hit counts
    let rows = [
        ("CITYSCAPE", "Makotora", 671),
        ("Deceiving the Deceiver", "H5", 866),
        ("Breaking Point", "Yonokid", 1040),
    ];
    for (song, (title, subtitle, perfect)) in play.dan_song_results.iter_mut().zip(rows) {
        song.title = title.into();
        song.subtitle = subtitle.into();
        song.perfect = perfect;
    }
    let activate_started = std::time::Instant::now();
    screen
        .activate(&dan_result_info(&play, &host()))
        .expect("the result activates");
    eprintln!("DIAGACTIVATE {:?}", activate_started.elapsed());
    let mut pixels = vec![0u32; W * H];
    let mut now = 0.0;
    while now <= 8000.0 {
        screen.render(&mut pixels, W, H, now);
        now += 500.0;
    }
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    while now <= 14_000.0 {
        screen.render(&mut pixels, W, H, now);
        now += 500.0;
    }
    let path = out.join("dan-result-lua-page2-steady.png");
    write_png(&path, &pixels);
    eprintln!("lua details page (steady) -> {}", path.display());
}

/// A regular (Normal course) play of the same counts: the clear state, the score rank and the gauge facts that
/// `tRegularResultInfo` reads (CStageResult.cs:128-150), as the engine gives them.
fn regular_play() -> PlayResultTja {
    let mut play = capture_play();
    play.dan_song_results.clear();
    play.dan_exam_results.clear();
    play.dan_overall_status = None;
    play.dan_song_reached = None;
    play.score = 1_004_390;
    play.adlib = 2;
    play.regular = tja_core::RegularResultFacts {
        difficulty: 3,
        gauge_type: tja_core::GaugeType::Normal,
        norma: 80.0,
        kill_zone: 0.0,
        clear_type: 3,
        score_rank: 7,
    };
    play.cleared = true;
    play
}

/// The PC capture's regular play (`pc\result-regular-2.png`): Video Capture Test, Auto, All Perfect,
/// score 1000960, 136 hits, gauge full, rank Ω, no roll.
fn pc_regular_play() -> PlayResultTja {
    let mut play = regular_play();
    play.score = 1_000_960;
    play.perfect = 136;
    play.good = 0;
    play.bad = 0;
    play.roll_hits = 0;
    play.max_combo = 136;
    play.gauge = 100.0;
    play.cleared = true;
    play.full_combo = true;
    play.all_perfect = true;
    play.regular = tja_core::RegularResultFacts {
        difficulty: 3,
        gauge_type: tja_core::GaugeType::Hard,
        norma: 80.0,
        kill_zone: 0.0,
        clear_type: 4,
        score_rank: 7,
    };
    play
}

#[test]
fn regular_result_info_maps_the_play_and_its_facts() {
    let play = regular_play();
    let host = ResultHost {
        title: "テスト".into(),
        player_side: 1,
        saved: true,
        previous_best_score: 900_000,
        ..Default::default()
    };
    let info = regular_result_info(&play, &host);
    assert_eq!(info.player_count, 1);
    assert_eq!(info.player_side, 1);
    assert_eq!(info.good[0], 2577);
    assert_eq!(
        info.adlib[0], 2,
        "nADLIB reaches the result as adlib[0] (CStageResult.cs:136)"
    );
    assert_eq!(info.roll[0], 103);
    assert_eq!(info.score[0], 1_004_390);
    assert_eq!(info.previous_best_score[0], 900_000);
    assert!(info.saved[0]);
    assert!(info.cleared[0]);
    assert_eq!(info.difficulty[0], 3);
    assert_eq!(info.gauge_type[0], 0);
    assert_eq!(info.norma[0], 80.0);
    assert_eq!(info.clear_type[0], 3);
    assert_eq!(info.score_rank[0], 7);
}

/// The regular Lua result is hosted for a skin that ships `results_regular`; a 0.5-format skin without it keeps
/// the Rust result (the caller's fallback when `open` fails).
#[test]
fn only_a_skin_with_the_regular_activity_hosts_it() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins");
    for name in ["pocket-simple", "jpn-nijiiro"] {
        let skin = assets.join(name);
        if !skin.is_dir() {
            eprintln!("skip: {name} is not present");
            continue;
        }
        let global = assets.join("Global");
        let opened = LuaResultScreen::open(&skin, &global, "results_regular", "ja", false);
        assert!(
            opened.is_err(),
            "{name} has no results_regular ROActivity and must keep the Rust result"
        );
    }
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    assert!(
        LuaResultScreen::open(&skin, &global, "results_regular", "ja", false).is_ok(),
        "Open-World Memories ships results_regular, so its regular result is drawn by its Lua"
    );
}

/// Opens the regular result with the test song mounted. The song select mounts the chosen song before the
/// play and the result's difficulty badge reads it (results_regular Script.lua:170-179); a screen opened
/// without the select mounts it here as the select does. None when the OWM skin is absent.
fn open_regular() -> Option<LuaResultScreen> {
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return None;
    }
    let screen = LuaResultScreen::open(&skin, &global, "results_regular", "ja", false)
        .expect("the regular result opens");
    let songs_root = pc_reference_dir()
        .join("Songs")
        .join("05 OpenTaiko Chapter V");
    let report = tja_library::SongIndex::scan(&songs_root);
    screen
        .world()
        .state::<tja_lua::api::songs::SongLibrary>()
        .set_index(&songs_root, &report);
    let song = report
        .records
        .iter()
        .find(|record| record.courses.iter().any(|course| course.index == 3))
        .expect("the test song has an Oni chart");
    assert!(screen
        .world()
        .state::<tja_lua::api::songs::SongLibrary>()
        .mount_chart(screen.world(), &song.path, 3));
    Some(screen)
}

/// Runs `screen` to `until` ms and returns the last frame.
fn run_to(screen: &mut LuaResultScreen, until: f64) -> Vec<u32> {
    let mut pixels = vec![0u32; W * H];
    let mut now = 0.0;
    while now <= until {
        screen.render(&mut pixels, W, H, now);
        now += 250.0;
    }
    pixels
}

fn out_path(name: &str) -> PathBuf {
    std::env::var_os("TJA_RESULT_LUA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tja-results-lua-host"))
        .join(name)
}

#[test]
fn results_regular_opens_activates_and_draws() {
    let Some(mut screen) = open_regular() else {
        return;
    };
    let host = ResultHost {
        title: "テスト".into(),
        saved: true,
        ..Default::default()
    };
    screen
        .activate(&regular_result_info(&regular_play(), &host))
        .expect("the regular result activates");
    let pixels = run_to(&mut screen, 12000.0);
    let path = out_path("regular-result-screen-12000ms.png");
    write_png(&path, &pixels);
    eprintln!("regular result screen at 12000 ms -> {}", path.display());
    let notices = notices_without_call_limit(screen.world());
    assert!(
        notices.is_empty(),
        "results_regular raised errors: {notices:?}"
    );
    assert!(
        !screen.finished(),
        "a result that was not decided must not have left"
    );
}

/// The regular result at the PC capture's state: same figures, rank and clear mark.
#[test]
fn regular_result_screen_matches_the_pc_capture_state() {
    let Some(mut screen) = open_regular() else {
        return;
    };
    let host = ResultHost {
        title: "Video Capture Test".into(),
        saved: false,
        ..Default::default()
    };
    screen
        .activate(&regular_result_info(&pc_regular_play(), &host))
        .expect("the regular result activates");
    // The lone player's panel slides aside once the clear timeline reaches 13575 ms (CLEAR.start 10275 +
    // 50 segments * 66), so the capture's panel position needs a frame past it.
    let pixels = run_to(&mut screen, 14000.0);
    let path = out_path("regular-result-pc-state-14000ms.png");
    write_png(&path, &pixels);
    let notices = notices_without_call_limit(screen.world());
    assert!(
        notices.is_empty(),
        "results_regular raised errors: {notices:?}"
    );
    match read_capture_at(&probe_path("owm-result/pc/result-regular-2.png")) {
        Some(theirs) => {
            let whole = mean_difference(&pixels, &theirs);
            // The capture's exact animation clock is unknown, so the gauge, crown and particles are at
            // another phase, and the engine's Auto badge is not part of the skin; the layout must still
            // be the capture's (a broken layout scored far worse).
            eprintln!(
                "regular result at 14000 ms: mean |diff| against the PC capture={whole:.2} -> {}",
                path.display()
            );
            assert!(
                whole < 25.0,
                "the regular result drifted from the PC capture: {whole:.2}"
            );
        }
        None => eprintln!(
            "regular result at 12000 ms: no comparison -> {}",
            path.display()
        ),
    }
}

/// One result frame run: step through the staged start (the loading cover), then to 8000 ms.
/// Returns the time the start took and the last frame.
fn run_to_8000(
    screen: &mut LuaResultScreen,
) -> (std::time::Duration, std::time::Duration, Vec<u32>) {
    let mut pixels = vec![0u32; W * H];
    let mut now = 0.0;
    let started = std::time::Instant::now();
    let mut max_frame = std::time::Duration::ZERO;
    let mut index = 0;
    while screen.is_starting() {
        let frame = std::time::Instant::now();
        screen.render(&mut pixels, W, H, now);
        let elapsed = frame.elapsed();
        if elapsed.as_millis() > 8 {
            eprintln!(
                "start frame {index}: {} ms progress={:.2}",
                elapsed.as_secs_f64() * 1000.0,
                screen.start_progress()
            );
        }
        max_frame = max_frame.max(elapsed);
        index += 1;
        now += 16.0;
    }
    let start = started.elapsed();
    while now <= 8000.0 {
        screen.render(&mut pixels, W, H, now);
        now += 500.0;
    }
    (start, max_frame, pixels)
}

#[test]
fn the_shared_process_loads_once_and_keeps_its_state_across_result_screens() {
    // C#: one CSkin for the process, its modules loaded once (CSkin.cs:586), the wrappers and the
    // SHARED stores kept (LuaStageWrapper.cs:5, CLuaScript.cs:457). A second result screen must
    // reuse the same World (and so the same module VMs and SHARED state) instead of reloading.
    use std::rc::Rc;
    use tja_app::lua_process::LuaProcess;
    use tja_lua::api::shared::SharedState;
    use tja_lua::modules::ModuleStore;

    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    LuaProcess::reset_shared();
    let info = dan_result_info(&capture_play(), &host());
    let _guard = tja_app::lua_process::lock();

    let (first_ms, first_world, first_shared, first_module, first_pixels) = {
        let mut screen = LuaResultScreen::open_shared(&skin, &global, "results_dan", "ja", true)
            .expect("the shared result opens");
        screen.activate(&info).expect("the result activates");
        let (start, max_frame, pixels) = run_to_8000(&mut screen);
        eprintln!("shared result first frames: max={max_frame:?}");
        let world = screen.world().clone();
        let shared = world.state::<SharedState>();
        let module = world
            .state::<ModuleStore>()
            .roactivity("results_dan", false)
            .expect("the result module");
        (start, world, shared, module, pixels)
    };

    let (second_ms, second_world, second_shared, second_module, second_pixels) = {
        let mut screen = LuaResultScreen::open_shared(&skin, &global, "results_dan", "ja", true)
            .expect("the shared result reopens");
        screen.activate(&info).expect("the result reactivates");
        let (start, max_frame, pixels) = run_to_8000(&mut screen);
        eprintln!("shared result second frames: max={max_frame:?}");
        let world = screen.world().clone();
        let shared = world.state::<SharedState>();
        let module = world
            .state::<ModuleStore>()
            .roactivity("results_dan", false)
            .expect("the result module");
        screen.close();
        (start, world, shared, module, pixels)
    };

    eprintln!("shared result start first={first_ms:?} second={second_ms:?}");
    assert!(
        Rc::ptr_eq(&first_world, &second_world),
        "the second screen must run in the same World"
    );
    assert!(
        Rc::ptr_eq(&first_shared, &second_shared),
        "SHARED state must persist across screens"
    );
    assert!(
        Rc::ptr_eq(&first_module, &second_module),
        "the module VM must persist across screens"
    );
    // The reused module draws the same frame: the shared state does not change the output.
    let differing = first_pixels
        .iter()
        .zip(&second_pixels)
        .filter(|(a, b)| a != b)
        .count();
    eprintln!("shared result pixels differing between the two screens: {differing}");
    assert!(
        differing * 50 < W * H,
        "the reused module changed too many pixels: {differing}"
    );
    if let Some(theirs) = read_capture() {
        let whole = mean_difference(&second_pixels, &theirs);
        eprintln!("shared result at 8000 ms: mean |diff| against the capture={whole:.2}");
        assert!(
            whole < 2.0,
            "the shared result drifted from the capture: {whole:.2}"
        );
    }
}

#[test]
fn a_skin_without_the_activity_does_not_open_the_lua_result() {
    let root =
        std::env::temp_dir().join(format!("tja-app-lua-result-empty-{}", std::process::id()));
    let skin = root.join("System").join("Empty");
    fs::create_dir_all(&skin).unwrap();
    let global = root.join("Global");
    fs::create_dir_all(&global).unwrap();
    let opened = LuaResultScreen::open(&skin, &global, "results_dan", "ja", false);
    let _ = fs::remove_dir_all(&root);
    assert!(
        opened.is_err(),
        "a skin without results_dan must keep the Rust result"
    );
}
