//! The Open-World Memories result endings (`Graphics/5_Game/9_End`, the 20 scripts) on the host: each must run
//! without an error and draw. The 15 modes a play can reach go through `EndingSkin` (`for_result`), and all 20
//! scripts also run directly as `LuaScript` with the same calls `EndingSkin` makes. Skipped without the skin.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tja_core::{DanExamStatus, PlayResultTja};
use tja_render::Frame;
use tja_skin::ending::{EndingMode, EndingSkin};
use tja_skin::lua::LuaScript;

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
fn owm_skin() -> PathBuf {
    pc_reference_dir()
        .join("System")
        .join("Open-World Memories")
}
const W: usize = 1920;
const H: usize = 1080;
/// The frames the endings are drawn at (ms); the last is after the hold of the normal endings.
const TIMES: [f64; 5] = [0.0, 1000.0, 2000.0, 4000.0, 6000.0];

fn play(
    cleared: bool,
    full_combo: bool,
    all_perfect: bool,
    dan: Option<DanExamStatus>,
    tower_failed: bool,
) -> PlayResultTja {
    PlayResultTja {
        regular: Default::default(),
        score: 1_000_000,
        rank_ceiling: 1_000_000,
        perfect: 100,
        good: 0,
        bad: 0,
        roll_hits: 0,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 100,
        gauge: if cleared { 80.0 } else { 0.0 },
        cleared,
        total_notes: 100,
        branch: 0,
        full_combo,
        all_perfect,
        dan_song_results: Vec::new(),
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: dan,
        dan_notes_total: 0,
        tower_failed,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

/// One play per reachable mode, with its course: regular 4 (course 0), dan 7 (course 5), tower 4 (course 6).
fn reachable_plays() -> Vec<(i32, &'static str, PlayResultTja)> {
    use DanExamStatus::{BetterSuccess, Failure, Success};
    vec![
        (0, "regular failed", play(false, false, false, None, false)),
        (0, "regular clear", play(true, false, false, None, false)),
        (
            0,
            "regular full combo",
            play(true, true, false, None, false),
        ),
        (
            0,
            "regular all perfect",
            play(true, true, true, None, false),
        ),
        (
            5,
            "dan failed",
            play(false, false, false, Some(Failure), false),
        ),
        (
            5,
            "dan red pass",
            play(true, false, false, Some(Success), false),
        ),
        (
            5,
            "dan red full combo",
            play(true, true, false, Some(Success), false),
        ),
        (
            5,
            "dan red perfect",
            play(true, true, true, Some(Success), false),
        ),
        (
            5,
            "dan gold pass",
            play(true, false, false, Some(BetterSuccess), false),
        ),
        (
            5,
            "dan gold full combo",
            play(true, true, false, Some(BetterSuccess), false),
        ),
        (
            5,
            "dan gold perfect",
            play(true, true, true, Some(BetterSuccess), false),
        ),
        (6, "tower dropout", play(false, false, false, None, true)),
        (6, "tower pass", play(true, false, false, None, false)),
        (6, "tower full combo", play(true, true, false, None, false)),
        (6, "tower perfect", play(true, true, true, None, false)),
    ]
}

fn lit(pixels: &[u32]) -> usize {
    pixels
        .iter()
        .filter(|pixel| **pixel & 0x00FF_FFFF != 0)
        .count()
}

fn ending_folders(root: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = std::fs::read_dir(root.join("Graphics/5_Game/9_End"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.join("Script.lua").is_file())
                .collect()
        })
        .unwrap_or_default();
    folders.sort();
    folders
}

#[test]
fn owm_endings_run_and_draw_on_the_host() {
    let root = owm_skin();
    if !EndingSkin::available(&root) {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }

    // 1. the reachable modes, as the session draws them
    let mut modes_seen: Vec<String> = Vec::new();
    for (course, label, result) in reachable_plays() {
        let mode = EndingMode::for_result(course, &result);
        let mut ending = EndingSkin::new(&root);
        let mut pixels = vec![0u32; W * H];
        for elapsed in TIMES {
            pixels.iter_mut().for_each(|p| *p = 0);
            ending
                .draw(
                    &mut Frame::new(&mut pixels, W, H),
                    1.0,
                    elapsed,
                    &result,
                    course,
                )
                .unwrap_or_else(|error| panic!("{label} ({mode:?}) at {elapsed} ms: {error}"));
        }
        let drawn = lit(&pixels);
        eprintln!("{label:<22} {mode:?}: lit pixels at 6000 ms = {drawn}");
        assert!(drawn > 0, "{label} ({mode:?}) draws nothing at 6000 ms");
        modes_seen.push(format!("{mode:?}"));
    }
    modes_seen.sort();
    modes_seen.dedup();
    assert_eq!(
        modes_seen.len(),
        15,
        "the 15 reachable modes: {modes_seen:?}"
    );

    // 2. the scripts directly, with the calls EndingSkin makes (set_result_context, init, playEndAnime, frames).
    // `InPlay_Dropout` is not drawn: 0.7.0.7 never references it (no `InPlay` or `Dropout` ending in the C# sources
    // except Tower_Dropout), and its folder has only `0.png` while its script indexes up to frame 32.
    let folders = ending_folders(&root);
    assert_eq!(
        folders.len(),
        20,
        "the 9_End folder has 20 scripts: {folders:?}"
    );
    for folder in folders.iter().filter(|f| !f.ends_with("InPlay_Dropout")) {
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        let mut script = LuaScript::load(&folder.join("Script.lua"))
            .unwrap_or_else(|e| panic!("{name} loads: {e}"));
        script
            .set_result_context(1, false, &[true], &[80.0])
            .unwrap_or_else(|e| panic!("{name} context: {e}"));
        let mut commands = Vec::new();
        script
            .init_into(&mut commands)
            .unwrap_or_else(|e| panic!("{name} init: {e}"));
        script
            .begin_end_anime(0)
            .unwrap_or_else(|e| panic!("{name} playEndAnime: {e}"));
        let mut textures = HashMap::new();
        let mut pixels = vec![0u32; W * H];
        let mut last = 0.0;
        for elapsed in TIMES {
            let mut frame = Frame::new(&mut pixels, W, H);
            script
                .end_frame_into(((elapsed - last) / 1000.0) as f32, 0, &mut commands)
                .unwrap_or_else(|e| panic!("{name} frame at {elapsed} ms: {e}"));
            script
                .draw_commands(&mut frame, &commands, 1.0, &mut textures)
                .unwrap_or_else(|e| panic!("{name} draw at {elapsed} ms: {e}"));
            last = elapsed;
        }
        let drawn = lit(&pixels);
        eprintln!("script {name:<32} lit pixels at 6000 ms = {drawn}");
        assert!(drawn > 0, "{name} draws nothing at 6000 ms");
    }
}
