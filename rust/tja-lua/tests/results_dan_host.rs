//! Host run of the Open-World Memories `results_dan` ROActivity (the Lua result screen) for the 例段 run of the
//! PC capture `auto-result3.png` (Failed, score 3004390, summary page). The host does what 0.7.0.7 does around
//! the activity (CStageResult.cs:785-863): the dan result background module (Graphics/7_DanResult/Script.lua,
//! draws Background.png at 0,0) is drawn first, then the results ROActivity; the nameplate is activated as
//! CNamePlate does, and Auto is on (the capture's Auto badge). The exams are ReiDan.tja's EXAM1-EXAM5.
//! The frames are written as PNG and compared with the capture. Skipped when the skin or capture is absent.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use mlua::MultiValue;
use tja_lua::api::config::ConfigStore;
use tja_lua::api::nameplate;
use tja_lua::api::result_info::{
    result_info_value, ResultDanGrade, ResultDanSong, ResultExam, ResultInfo,
};
use tja_lua::modules::ModuleStore;
use tja_lua::{Env, ModuleRegistry, World};
use tja_render::Frame;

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
/// The frames written and compared (ms after the activation).
const SAMPLE_MS: [i64; 3] = [1000, 4000, 8000];
/// `ExamStatus` as the C# enum orders it: Failure, Success, BetterSuccess.
const FAILURE: i64 = 0;
const BETTER_SUCCESS: i64 = 2;
/// `Exam.Type` (Dan-C.cs:201): Gauge, JudgeBad, PercentPerfect, Roll.
const GAUGE: i64 = 0;
const JUDGE_BAD: i64 = 3;
const ACCURACY: i64 = 8;
const ROLL: i64 = 5;
/// `Exam.Range`: 0 more than, 1 less than.
const MORE: i64 = 0;
const LESS: i64 = 1;

fn out_dir() -> PathBuf {
    std::env::var_os("TJA_RESULT_LUA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tja-results-lua"))
}

fn exam(kind: i64, range: i64, value: i64, amount: i64, percent: i64, status: i64) -> ResultExam {
    ResultExam {
        kind,
        range,
        value,
        amount,
        percent,
        status,
        previous_best_amount: -1,
        songs: Vec::new(),
    }
}

/// The 例段 run as the result stage hands it over (CStageResult.cs:156-231), with the values of the capture.
fn capture_info() -> ResultInfo {
    let mut info = ResultInfo {
        title: "例段".into(),
        player_count: 1,
        player_side: 0,
        ..Default::default()
    };
    info.good[0] = 2577;
    info.roll[0] = 103;
    info.max_combo[0] = 2577;
    info.score[0] = 3_004_390;
    // no record for this chart before the Auto play: no best (the capture shows no best line nor 自己ベスト更新)
    info.previous_best_score[0] = 0;
    // the capture is an Auto play: an Auto play does not go into the save (CStageResult.cs:197 IsScoreValid,
    // LuaResultInfo.cs:24), so the screen shows no best line (results_dan Script.lua drawBest)
    info.saved[0] = false;
    info.gauge[0] = 100.0;
    info.total_hits = 2680;
    info.dan_combo = 2;
    info.dan_result = 0;
    info.dan_tick = 5; // ReiDan.tja DANTICK:5
    info.dan_tick_color = (0, 170, 255, 255); // DANTICKCOLOR:#00aaff, the blue plate
    info.song_reached = 2; // the three songs were played (CStageResult.cs:171, NowShowingNumber)
    info.exam_song = 2;
    info.dan_songs = [(6, 6.0, 24), (7, 7.0, 64), (7, 7.0, 15)]
        .into_iter()
        .map(|(level, decimal, roll)| ResultDanSong {
            difficulty: 3,
            level,
            level_decimal: decimal,
            roll,
            ..Default::default()
        })
        .collect();
    // EXAM1 g,92,100,m | EXAM2 jb,35,16,l | EXAM3 a,88,94,m | EXAM4 r per song | EXAM5 jb per song
    // (ReiDan.tja:12-14, 25-26, 111-112, 260-261). A "less than" exam's Amount is what was left (the value
    // minus the count), so a count of 0 is Amount == value.
    // the per-song rolls 24, 64, 15 (sum 103 = info.roll); the whole tile is the first song's (CStageResult.cs:224)
    let mut roll = exam(ROLL, MORE, 18, 24, 0, BETTER_SUCCESS);
    roll.songs = vec![
        Some(exam(ROLL, MORE, 18, 24, 0, BETTER_SUCCESS)),
        Some(exam(ROLL, MORE, 40, 64, 0, BETTER_SUCCESS)),
        Some(exam(ROLL, MORE, 16, 15, 0, FAILURE)),
    ];
    let mut judge_per_song = exam(JUDGE_BAD, LESS, 10, 10, 0, BETTER_SUCCESS);
    judge_per_song.songs = vec![
        Some(exam(JUDGE_BAD, LESS, 10, 10, 0, BETTER_SUCCESS)),
        Some(exam(JUDGE_BAD, LESS, 15, 15, 0, BETTER_SUCCESS)),
        Some(exam(JUDGE_BAD, LESS, 25, 25, 0, BETTER_SUCCESS)),
    ];
    info.exams = vec![
        exam(GAUGE, MORE, 92, 100, 100, BETTER_SUCCESS),
        exam(JUDGE_BAD, LESS, 35, 35, 0, BETTER_SUCCESS),
        exam(ACCURACY, MORE, 88, 100, 100, BETTER_SUCCESS),
        roll,
        judge_per_song,
    ];
    info.dan_grade = ResultDanGrade {
        title: "例段".into(),
        gold: false,
        tier: 0,
    };
    info
}

/// The dan result background module (Graphics/7_DanResult/Script.lua: `Background.png` at (0,0)), flattened
/// over black as the first thing the frame draws (CStageResult.cs:857-858).
fn background(skin: &Path) -> Option<Vec<u32>> {
    let file = fs::File::open(
        skin.join("Graphics")
            .join("7_DanResult")
            .join("Background.png"),
    )
    .ok()?;
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    let channels = match info.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        _ => return None,
    };
    let mut out = vec![0u32; W * H];
    for y in 0..(info.height as usize).min(H) {
        for x in 0..(info.width as usize).min(W) {
            let at = (y * info.width as usize + x) * channels;
            let a = if channels == 4 {
                buffer[at + 3] as u32
            } else {
                255
            };
            let blend = |c: u8| (c as u32 * a + 127) / 255;
            out[y * W + x] =
                (blend(buffer[at]) << 16) | (blend(buffer[at + 1]) << 8) | blend(buffer[at + 2]);
        }
    }
    Some(out)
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

/// The capture as RGB, decoded.
fn read_capture() -> Option<Vec<[u8; 3]>> {
    let file = fs::File::open(probe_path("pc/shots/auto-result3.png")).ok()?;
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

/// Mean absolute difference per channel over the whole frame and over the summary panel.
fn compare(ours: &[u32], theirs: &[[u8; 3]]) -> (f64, f64) {
    let diff = |a: [u8; 3], b: [u8; 3]| {
        (0..3)
            .map(|c| (a[c] as f64 - b[c] as f64).abs())
            .sum::<f64>()
            / 3.0
    };
    let mine: Vec<[u8; 3]> = ours
        .iter()
        .map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    let all = mine
        .iter()
        .zip(theirs)
        .map(|(a, b)| diff(*a, *b))
        .sum::<f64>()
        / (W * H) as f64;
    // the summary panel of the capture (x 590..1790, y 410..590)
    let (mut sum, mut count) = (0.0, 0usize);
    for y in 410..590 {
        for x in 590..1790 {
            sum += diff(mine[y * W + x], theirs[y * W + x]);
            count += 1;
        }
    }
    (all, sum / count as f64)
}

#[test]
fn results_dan_lua_draws_the_capture_summary() {
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let mut env = Env::new(skin.clone());
    env.global_dir = Some(global);
    env.resolution = (1920, 1080);
    env.lang = "ja".to_string();
    let world: Rc<World> = World::new(env);
    // as LuaDanScreen::open does (lua_dan.rs:86-106): the skin nameplate, the Auto status, then the modules
    let config = tja_skin::SkinConfig::load(&skin).unwrap_or_default();
    nameplate::install_skin_nameplate(&world, &skin, &config);
    world.state::<ConfigStore>().set_language("ja");
    world.state::<ConfigStore>().set_auto_status(0, true);
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let _ = nameplate::install_script_nameplate(&world);
    let module = world
        .state::<ModuleStore>()
        .roactivity("results_dan", false)
        .expect("results_dan is loaded");

    let info = capture_info();
    let lua = module.borrow().vm.lua.clone();
    let value = result_info_value(&lua, &info).expect("the info object");
    world.set_time(0, 0.0);
    let _ = module.borrow_mut().activate((value,));
    let capture = read_capture();
    let backdrop = background(&skin).expect("the dan result background is readable");
    let out = out_dir();
    let mut pixels = vec![0u32; W * H];
    let mut ms = 0i64;
    let mut frames = 0usize;
    while ms <= *SAMPLE_MS.last().unwrap() {
        world.set_time(ms, 1.0 / 60.0);
        pixels.copy_from_slice(&backdrop);
        {
            let mut frame = Frame::new(&mut pixels, W, H);
            world.scope_frame(&mut frame, || {
                let _ = module.borrow_mut().update(MultiValue::new());
                let _ = module.borrow_mut().draw(MultiValue::new());
            });
        }
        frames += 1;
        if SAMPLE_MS.contains(&ms) {
            let path = out.join(format!("results-dan-lua-{ms:05}ms.png"));
            write_png(&path, &pixels);
            match &capture {
                Some(theirs) => {
                    let (all, panel) = compare(&pixels, theirs);
                    eprintln!("results_dan at {ms} ms: mean |diff| whole={all:.2} summary-panel={panel:.2} -> {}", path.display());
                }
                None => eprintln!(
                    "results_dan at {ms} ms: no comparison (capture unreadable) -> {}",
                    path.display()
                ),
            }
        }
        ms += 32;
    }
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();
    eprintln!("frames drawn: {frames}; notices: {notices:?}");
    assert!(
        notices.iter().all(|n| !n.contains("results_dan")),
        "results_dan raised errors: {notices:?}"
    );
}
