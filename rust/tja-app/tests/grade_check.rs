//! Host probe for the Open-World Memories dan grade screen (results_dan Script.lua's `grade` page):
//! the big kanji and the character. Renders the synthetic fixture names ("Synthetic Dan 1" -> grade title
//! "Run1") and a regular dan name ("十段"), and writes the frames under
//! `TJAPOCKET_PROBE_OUT` (or a temporary folder). Skipped when the skin is not present.

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_app::lua_result::{dan_result_info, LuaResultScreen, ResultHost};
use tja_core::{DanSongResult, DanTickColor, PlayResultTja};
use tja_lua::api::input::Pad;
use tja_lua::api::result_info::ResultDanGrade;
use tja_lua::api::savefile::SaveState;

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
fn nijiiro_chara_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/11_Characters/0")
}
fn out_dir() -> PathBuf {
    std::env::var_os("TJAPOCKET_PROBE_OUT")
        .map(PathBuf::from)
        .map(|root| root.join("grade-check"))
        .unwrap_or_else(|| std::env::temp_dir().join("tjapocket-grade-check"))
}
const W: usize = 1920;
const H: usize = 1080;

fn play() -> PlayResultTja {
    let song = DanSongResult {
        title: "CITYSCAPE".into(),
        subtitle: String::new(),
        difficulty: 3,
        level: 7,
        level_decimal: Some(7.0),
        score: 0,
        perfect: 10,
        good: 0,
        bad: 0,
        roll_hits: 0,
        max_combo: 10,
        tick: 0,
        tick_color: DanTickColor::WHITE,
        title_show: false,
    };
    PlayResultTja {
        regular: Default::default(),
        score: 125_000,
        rank_ceiling: 125_000,
        perfect: 10,
        good: 0,
        bad: 0,
        roll_hits: 0,
        adlib: 0,
        mine: 0,
        mine_avoid: 0,
        max_combo: 10,
        gauge: 18.0,
        cleared: true,
        total_notes: 10,
        branch: 0,
        full_combo: false,
        all_perfect: false,
        dan_song_results: vec![song],
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: Some(0),
        dan_overall_status: Some(tja_core::DanExamStatus::Success),
        dan_notes_total: 0,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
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

fn press(screen: &mut LuaResultScreen, pixels: &mut [u32], now: &mut f64, pad: Pad) {
    screen.pad(pad, true);
    screen.render(pixels, W, H, *now);
    *now += 50.0;
    screen.pad(pad, false);
    screen.render(pixels, W, H, *now);
    *now += 50.0;
}

/// Renders the grade page for one dan title and saves a frame at every kanji step.
fn render_grade(
    tag: &str,
    song_title: &str,
    grade_title: &str,
    out: &Path,
    character: Option<&str>,
    global: &Path,
) {
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let mut screen = LuaResultScreen::open(&skin, global, "results_dan", "ja", false)
        .expect("the dan result opens");
    let world = screen.world().clone();
    if let Some(character) = character {
        world
            .state::<SaveState>()
            .with(&world, 0, |data| data.character = character.into());
    }
    let mut host = ResultHost {
        title: song_title.into(),
        saved: true,
        dan_grade_change: 1,
        dan_grade: ResultDanGrade {
            title: grade_title.into(),
            gold: false,
            tier: 0,
        },
        ..Default::default()
    };
    host.previous_nameplate_dan = ResultDanGrade {
        title: "初段".into(),
        gold: false,
        tier: 0,
    };
    screen
        .activate(&dan_result_info(&play(), &host))
        .expect("the result activates");
    let mut pixels = vec![0u32; W * H];
    let mut now = 0.0;
    while now <= 8000.0 {
        screen.render(&mut pixels, W, H, now);
        now += 500.0;
    }
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    press(&mut screen, &mut pixels, &mut now, Pad::DECIDE);
    // the grade page: kanji at 900 + 700*i, the character jump around 7.3 s
    let mut ms = 0.0;
    while ms <= 10_000.0 {
        screen.render(&mut pixels, W, H, now);
        let stamp = ms as i64;
        if (1000..=4000).contains(&stamp) || stamp % 1000 == 0 {
            write_png(&out.join(format!("{tag}-{ms:05}ms.png")), &pixels);
        }
        now += 250.0;
        ms += 250.0;
    }
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();
    eprintln!("{tag}: notices {notices:?}");
}

#[test]
fn grade_screen_kanji_and_character() {
    let skin = pc_reference_dir()
        .join("System")
        .join("Open-World Memories");
    let global = pc_reference_dir().join("Global");
    if !skin.is_dir() || !global.is_dir() {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    }
    let out = out_dir();
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).unwrap();
    render_grade("dan1", "Synthetic Dan 1", "Run1", &out, None, &global);
    render_grade("judan", "十段", "十段", &out, None, &global);

    // The nijiiro0 character: a 0.5-format folder with Normal/Clear art but no Result_Clear,
    // so Result/Clear only draws when the load resolves to its alternative (Game/Clear), as C# does.
    let chara_root =
        std::env::temp_dir().join(format!("tja-grade-check-chara-{}", std::process::id()));
    let _ = fs::remove_dir_all(&chara_root);
    copy_dir(&global, &chara_root.join("Global"));
    fs::create_dir_all(chara_root.join("Global/Characters/nijiiro0")).unwrap();
    fs::copy(
        pc_reference_dir().join("CharaScript.lua"),
        chara_root.join("CharaScript.lua"),
    )
    .unwrap();
    let src = nijiiro_chara_dir();
    fs::copy(
        src.join("CharaConfig.txt"),
        chara_root.join("Global/Characters/nijiiro0/CharaConfig.txt"),
    )
    .unwrap();
    for rel in ["Normal/0.png", "Clear/0.png"] {
        let dst = chara_root.join("Global/Characters/nijiiro0").join(rel);
        fs::create_dir_all(dst.parent().unwrap()).unwrap();
        fs::copy(src.join(rel), dst).unwrap();
    }
    render_grade(
        "nijiiro0",
        "Synthetic Dan 1",
        "Run1",
        &out,
        Some("nijiiro0"),
        &chara_root.join("Global"),
    );
    let _ = fs::remove_dir_all(&chara_root);
}
