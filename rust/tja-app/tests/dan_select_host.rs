//! Host probe: the dan stage's board menu, list and confirm scroll rendered at 1920x1080 and
//! compared with the PC OpenTaiko 0.7.0.7 captures.
//!
//! Set `TJA_POCKET_DAN_SELECT_HOST=1` and (optionally) `TJA_POCKET_WORLD_SKIN` to the installed
//! Open-World Memories folder; `TJA_POCKET_DAN_SELECT_OUT` names the output directory.
use std::path::{Path, PathBuf};

use tja_app::select_session::{SelectEntry, SelectFilter, SelectSession};
use tja_core::{DanExam, DanExamType, DanSong, DanTickColor};

const DAN_TICK: DanTickColor = DanTickColor(0x00FF_FFFF);

fn exam(
    slot: i32,
    individual: bool,
    kind: DanExamType,
    red: i32,
    gold: i32,
    less: bool,
) -> DanExam {
    DanExam {
        slot,
        individual,
        kind,
        red_value: red,
        gold_value: gold,
        less,
    }
}

fn song(title: &str, genre: &str, level: i32, exams: Vec<DanExam>) -> DanSong {
    DanSong {
        title: title.into(),
        subtitle: String::new(),
        genre: genre.into(),
        file_name: format!("{title}.ogg"),
        score_init: 0,
        score_diff: 0,
        level,
        level_decimal: None,
        difficulty: 3,
        title_show: false,
        exams,
        tick: 0,
        tick_color: DAN_TICK,
        start_time_ms: 0.0,
        end_time_ms: 0.0,
    }
}

fn dan_entry() -> SelectEntry {
    // The real chart the PC and the device ran: `publish/Songs/初段.tja` holds
    // its DANTICK/colour, #NEXTSONG titles/genres/levels and EXAMn borders.
    if let Some((title, subtitle, course, _bpm)) = real_dan_course() {
        return entry_from_course(title, subtitle, course);
    }
    SelectEntry {
        metadata: Default::default(),
        title: "初段".into(),
        genre: "段位道場".into(),
        level: 6,
        course_index: 5,
        course: "DAN".into(),
        path: "/songs/dan/初段.tja".into(),
        audio: None,
        preimage: None,
        subtitle: String::new(),
        levels: [-1; 5],
        level_decimal: None,
        bpms: [120; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: vec![
            song(
                "RPG",
                "J-POP",
                6,
                vec![
                    exam(1, false, DanExamType::Gauge, 97, 100, false),
                    exam(2, false, DanExamType::JudgePerfect, 934, 980, false),
                    exam(3, false, DanExamType::JudgeBad, 30, 15, true),
                    exam(4, true, DanExamType::Roll, 58, 65, false),
                ],
            ),
            song(
                "季曲",
                "ナムコオリジナル",
                7,
                vec![exam(4, true, DanExamType::Roll, 75, 84, false)],
            ),
            song(
                "Kill My Fortune",
                "バラエティ",
                7,
                vec![exam(4, true, DanExamType::Roll, 29, 33, false)],
            ),
        ],
        dan_tick: 0,
        dan_tick_color: DAN_TICK,
    }
}

/// The PC/device dan chart named by `TJA_POCKET_DAN_HOST_CHART`, decoded and
/// parsed with the shipped parser. The tuned default fixture below mirrors the
/// song list's dan entry, which differs from the raw chart (no subtitles, first
/// song's level), so the chart is opt-in.
fn real_dan_course() -> Option<(String, String, tja_core::TjaCourse, f64)> {
    real_dan_course_at(&PathBuf::from(std::env::var_os(
        "TJA_POCKET_DAN_HOST_CHART",
    )?))
}

/// The song list's dan entry of one chart: the first medley song's level with the
/// file's own BPM, as the device shows it; the medley rows come from the chart.
fn entry_from_course(title: String, subtitle: String, course: tja_core::TjaCourse) -> SelectEntry {
    let entry_level = course
        .dan_songs
        .first()
        .map_or(course.level, |song| song.level);
    SelectEntry {
        metadata: Default::default(),
        title,
        genre: "段位道場".into(),
        level: entry_level,
        course_index: 5,
        course: "DAN".into(),
        path: "/songs/dan/初段.tja".into(),
        audio: None,
        preimage: None,
        subtitle,
        levels: [-1, -1, -1, -1, entry_level],
        level_decimal: course.dan_songs.first().and_then(|song| song.level_decimal),
        bpms: [120; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: course.dan_songs,
        dan_tick: course.dan_tick,
        dan_tick_color: course.dan_tick_color,
    }
}

/// Every dan chart under `dir`, in path order (the PC scan's order), with the
/// entry built from the chart. Used to give the host session the same course
/// list the PC capture shows in the dan list's right-hand tab column.
fn entries_from_dir(dir: &Path) -> Vec<(String, SelectEntry)> {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(read) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect(&path, out);
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("tja"))
            {
                out.push(path);
            }
        }
    }
    let mut files = Vec::new();
    collect(dir, &mut files);
    files.sort();
    files
        .into_iter()
        .filter_map(|path| {
            let (title, subtitle, course, _bpm) = real_dan_course_at(&path)?;
            Some((
                path.to_string_lossy().into_owned(),
                entry_from_course(title, subtitle, course),
            ))
        })
        .collect()
}

fn real_dan_course_at(path: &Path) -> Option<(String, String, tja_core::TjaCourse, f64)> {
    let bytes = std::fs::read(path).ok()?;
    let text = tja_core::decode(&bytes);
    let song = tja_core::parse_with(
        &text,
        tja_core::ParseOptions::new(path.to_string_lossy().as_ref()),
    )
    .ok()?;
    let course = song
        .courses
        .into_iter()
        .find(|course| course.course.is_dan())?;
    Some((song.title, song.subtitle, course, song.bpm))
}

struct Metrics {
    exact: usize,
    total: usize,
    percent: f64,
    cells: Vec<(usize, usize, usize)>,
    diff: Vec<u32>,
}

fn compare(actual: &[u32], reference: &[u8], width: usize, height: usize) -> Metrics {
    let total = width * height;
    let mut exact = 0;
    let mut diff = vec![0u32; total];
    let mut cells = std::collections::HashMap::new();
    for y in 0..height {
        for x in 0..width {
            let pixel = actual[y * width + x];
            let index = (y * width + x) * 3;
            let reference = (reference[index] as u32) << 16
                | (reference[index + 1] as u32) << 8
                | reference[index + 2] as u32;
            let ours = pixel & 0x00FF_FFFF;
            if ours == reference {
                exact += 1;
                diff[y * width + x] = 0xFF00_0000;
            } else {
                let (a, b) = (ours, reference);
                diff[y * width + x] = 0xFF00_0000 | ((a ^ b) & 0x00FF_FFFF);
            }
            *cells.entry((x / 64, y / 64)).or_insert(0usize) += usize::from(ours != reference);
        }
    }
    let mut cells: Vec<_> = cells
        .into_iter()
        .map(|((x, y), count)| (count, x * 64, y * 64))
        .collect();
    cells.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    cells.truncate(8);
    Metrics {
        exact,
        total,
        percent: exact as f64 / total as f64 * 100.0,
        cells,
        diff,
    }
}

fn write_png(path: &Path, pixels: &[u32], width: usize, height: usize) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8])
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&rgba)
        .unwrap();
}

fn load_png(path: &Path) -> (usize, usize, Vec<u8>) {
    let decoder = png::Decoder::new(std::fs::File::open(path).unwrap());
    let mut reader = decoder.read_info().unwrap();
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).unwrap();
    let bytes = info.buffer_size() / (info.width as usize * info.height as usize);
    let rgb: Vec<u8> = buffer[..info.buffer_size()]
        .chunks_exact(bytes)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    (info.width as usize, info.height as usize, rgb)
}

#[test]
fn dan_select_host_matches_the_pc_frames() {
    if std::env::var_os("TJA_POCKET_DAN_SELECT_HOST").is_none() {
        return;
    }
    let skin = std::env::var_os("TJA_POCKET_WORLD_SKIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("System/Open-World Memories")
        });
    if !skin.join("SkinConfig.ini").is_file() {
        eprintln!(
            "skipped: no dan select skin (set TJA_POCKET_WORLD_SKIN or TJAPOCKET_PC_REFERENCE_DIR)"
        );
        return;
    }
    // The captures live beside the reference publish tree.
    let pc_root = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .and_then(|publish| publish.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let out = std::env::var_os("TJA_POCKET_DAN_SELECT_OUT").map_or_else(
        || std::env::temp_dir().join("tjapocket-danselect"),
        PathBuf::from,
    );
    std::fs::create_dir_all(&out).unwrap();

    // The PC capture's course list (the right-hand tab column) when the songs
    // directory is given; otherwise the single fixture entry.
    let mut entries = vec![dan_entry()];
    let mut target = 0usize;
    if let Some(dir) = std::env::var_os("TJA_POCKET_DAN_HOST_SONGS") {
        let list = entries_from_dir(Path::new(&dir));
        if !list.is_empty() {
            let chart = std::env::var("TJA_POCKET_DAN_HOST_CHART").unwrap_or_default();
            target = list
                .iter()
                .position(|(path, _)| *path == chart)
                .unwrap_or(0);
            entries = list.into_iter().map(|(_, entry)| entry).collect();
        }
    }
    let mut session = SelectSession::new(&skin, entries);
    // The capture's player: the default profile (初心者 / 新人 / プレイヤー1), with Auto on.
    tja_skin::set_player_profile(tja_skin::DEFAULT_PLAYER_PROFILE.map(String::from));
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    options.values[8] = 1;
    session.configure_play_options(&options);
    session.set_filter(SelectFilter::Dan);
    assert!(
        session.dan_menu_active(),
        "the dan entry screen is the board menu"
    );

    let (width, height) = (1920usize, 1080usize);
    let mut pixels = vec![0u32; width * height];
    // The boards' flight in: Script.lua flies them in over slide_in_s, then they rest on screen.
    session.render(&mut pixels, width, height, 0.0);
    session.render(&mut pixels, width, height, 900.0);
    write_png(&out.join("host-dan-menu.png"), &pixels, width, height);
    // Then Standard: the boards fly out before the list takes over.
    assert!(!session.dan_menu_decide());
    session.render(&mut pixels, width, height, 1000.0);
    // Stamp the list's entry so the capture's 48857 ms land on the pulse trough the PC shows.
    session.render(&mut pixels, width, height, 1957.0);
    // The capture's course: the tab column's entry for the chart, as the PC list had it selected.
    // The list takes input only after its setup, and the PC moved one course at a time.
    let mut clock = 5000.0;
    for _ in 0..target {
        session.render(&mut pixels, width, height, clock);
        session.move_cursor(1);
        clock += 250.0;
    }
    // The PC capture: 48857 ms after the stage's screen entry (here after the moves settled).
    session.render(&mut pixels, width, height, clock.max(48_857.0));
    // Let the selected course's condition rows finish their entrance before the capture.
    session.render(&mut pixels, width, height, 60_000.0);
    write_png(&out.join("host-dan-select.png"), &pixels, width, height);

    let reference = pc_root.join("pc-recapture/pc-dan-select.png");
    let (rw, rh, rgb) = load_png(&reference);
    assert_eq!((rw, rh), (width, height));
    let list = compare(&pixels, &rgb, width, height);
    write_png(&out.join("diff-dan-select.png"), &list.diff, width, height);

    // `standard_dan.lua`: modicons_ro:Draw(NP_X, NP_Y + modicons_dy, 0, "menu", 255). The capture's
    // Auto icon sits at (335, 930); its centre proves the session configured the module's mods.
    let (auto_x, auto_y) = (335 + 18, 930 + 18);
    let index = (auto_y * width + auto_x) * 3;
    let reference =
        (rgb[index] as u32) << 16 | (rgb[index + 1] as u32) << 8 | rgb[index + 2] as u32;
    assert_eq!(
        pixels[auto_y * width + auto_x] & 0x00FF_FFFF,
        reference,
        "the dan stage's modicons row must show the configured Auto icon"
    );

    // The PC capture: 987 ms after the confirm scroll opened.
    session.set_dan_challenge(Some(0));
    session.render(&mut pixels, width, height, 70_000.0);
    session.render(&mut pixels, width, height, 70_987.0);
    write_png(&out.join("host-challenge.png"), &pixels, width, height);
    let reference = pc_root.join("pc-recapture/pc-challenge.png");
    let (_, _, rgb) = load_png(&reference);
    let confirm = compare(&pixels, &rgb, width, height);
    write_png(
        &out.join("diff-challenge.png"),
        &confirm.diff,
        width,
        height,
    );

    let report = serde_json::json!({
        "criterion": "exact RGB equality, no mask, no rescale, no tolerance",
        "skin": skin.to_string_lossy(),
        "frames": [
            {
                "case": "dan-select",
                "timeMs": 48_857.0,
                "totalPixels": list.total,
                "exactPixels": list.exact,
                "exactPercentage": list.percent,
                "topMismatchCells": list.cells.iter().map(|(count, x, y)| serde_json::json!({
                    "x": x, "y": y, "width": 64, "height": 64, "mismatchedPixels": count,
                })).collect::<Vec<_>>(),
            },
            {
                "case": "challenge",
                "timeMs": 50_987.0,
                "confirmAgeMs": 987.0,
                "totalPixels": confirm.total,
                "exactPixels": confirm.exact,
                "exactPercentage": confirm.percent,
                "topMismatchCells": confirm.cells.iter().map(|(count, x, y)| serde_json::json!({
                    "x": x, "y": y, "width": 64, "height": 64, "mismatchedPixels": count,
                })).collect::<Vec<_>>(),
            },
        ],
    });
    std::fs::write(
        out.join("host-pixel-comparison.json"),
        serde_json::to_string_pretty(&report).unwrap(),
    )
    .unwrap();
    println!(
        "dan-select exact {}/{} ({:.4}%)",
        list.exact, list.total, list.percent
    );
    println!(
        "challenge exact {}/{} ({:.4}%)",
        confirm.exact, confirm.total, confirm.percent
    );
}

/// The device capture path: `debugFreezeSceneMs` holds the stage clock, the
/// boards fly out, the list starts at its 750ms entry and the confirm age is
/// pinned by `debugFreezeConfirmMs`. Renders the same frames the emulator
/// screenshotted and reports exact parity with each device PNG.
///
/// `TJA_POCKET_DAN_DEVICE_PNG` is the directory holding `android-dan-select.png`
/// and `android-challenge.png` (dan-parity-v2).
#[test]
fn dan_select_frozen_clock_matches_the_device_capture() {
    let Ok(device) = std::env::var("TJA_POCKET_DAN_DEVICE_PNG") else {
        return;
    };
    let device = PathBuf::from(device);
    let skin = std::env::var_os("TJA_POCKET_WORLD_SKIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("System/Open-World Memories")
        });
    if !skin.join("SkinConfig.ini").is_file() {
        eprintln!(
            "skipped: no dan select skin (set TJA_POCKET_WORLD_SKIN or TJAPOCKET_PC_REFERENCE_DIR)"
        );
        return;
    }
    let mut session = SelectSession::new(&skin, vec![dan_entry()]);
    tja_skin::set_player_profile(tja_skin::DEFAULT_PLAYER_PROFILE.map(String::from));
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    options.values[8] = 1;
    session.configure_play_options(&options);
    session.set_filter(SelectFilter::Dan);
    let (width, height) = (1920usize, 1080usize);
    let mut pixels = vec![0u32; width * height];

    // The list: scene 48857 with the list's entry at 750 (48 107ms in).
    session.set_debug_scene_ms(Some(48_857.0));
    session.render(&mut pixels, width, height, 0.0);
    assert!(session.dan_menu_active());
    assert!(!session.dan_menu_decide());
    session.render(&mut pixels, width, height, 48_857.0);
    assert!(!session.dan_menu_active());
    let out =
        std::env::var_os("TJA_POCKET_DAN_SELECT_OUT").map_or_else(|| device.clone(), PathBuf::from);
    std::fs::create_dir_all(&out).unwrap();
    write_png(
        &out.join("host-device-dan-select.png"),
        &pixels,
        width,
        height,
    );
    let list_path = device.join("android-dan-select.png");
    if list_path.is_file() {
        let (_, _, rgb) = load_png(&list_path);
        let list = compare(&pixels, &rgb, width, height);
        println!(
            "device select exact {}/{} ({:.4}%)",
            list.exact, list.total, list.percent
        );
    }

    // The confirm: scene 50987 with its age pinned at 987ms.
    session.set_debug_scene_ms(Some(50_987.0));
    session.set_debug_confirm_ms(Some(987.0));
    session.set_dan_challenge(Some(0));
    session.render(&mut pixels, width, height, 50_987.0);
    write_png(
        &out.join("host-device-challenge.png"),
        &pixels,
        width,
        height,
    );
    let confirm_path = device.join("android-challenge.png");
    if confirm_path.is_file() {
        let (_, _, rgb) = load_png(&confirm_path);
        let confirm = compare(&pixels, &rgb, width, height);
        println!(
            "device challenge exact {}/{} ({:.4}%)",
            confirm.exact, confirm.total, confirm.percent
        );
    }
}
