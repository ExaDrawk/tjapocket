//! Host renderer for Dan-i gameplay frames.
//!
//! Point `TJA_DAN_HOST_CHART` at a dan `.tja` (for example the device's
//! `Songs/Nijiiro2022/0 Blue/1/初段.tja`) and this writes 1920x1080 frames of
//! the requested chart times, so a PC capture can be paired with a host frame
//! by chart time instead of by image similarity.
//!
//! Optional environment:
//! - `TJA_DAN_HOST_SKIN`   skin directory (default: the Open-World Memories
//!   reference below, else the bundled `jpn-nijiiro` skin)
//! - `TJA_DAN_HOST_TIMES`  comma separated chart milliseconds (default
//!   `23500,130000,290000`)
//! - `TJAPOCKET_PC_REFERENCE_DIR` PC reference tree used when no skin is given
//! - `TJA_DAN_HOST_OUTPUT` output directory (default: a temporary
//!   `tjapocket-dan-host-frames` folder)
//! - `TJA_DAN_HOST_STEP_MS` clock step while advancing to each time (default
//!   16.6667, the device's 60fps frame)
//! - `TJA_DAN_HOST_BACKGROUND` seasonal dan preset (default `Winter`, the
//!   v4b device captures; use `Spring` for the PC captures)
//! - `TJA_DAN_HOST_PLAYER_NAME` nameplate name (default `P1`, matching the PC
//!   and device captures)
//! - `TJA_DAN_HOST_SEED` deterministic skin seed (default 0; the device's
//!   `debugFreezeChartMs` path writes the same `debug_seed=0`)
//! - `TJA_DAN_HOST_ROLLS_PER_SEC` autoplay roll rate (OpenTaiko `RollsPerSec`,
//!   -1..=1000 where -1 is uncapped and 0 is no autoroll; unset keeps the
//!   OpenTaiko default 15)
//! - `TJA_DAN_HOST_BALLOON_HITS_PER_SEC` autoplay balloon rate (OpenTaiko
//!   `BalloonHitsPerSec`, same range; unset keeps the default 30)
//!
//! The test is skipped when the chart is unset or missing so the workspace
//! suite stays independent of local song data.

use std::path::{Path, PathBuf};

use tja_app::Session;

fn write_bmp(path: &Path, pixels: &[u32], width: usize, height: usize) {
    let row_pad = (4 - (width * 3) % 4) % 4;
    let data_size = (width * 3 + row_pad) * height;
    #[allow(clippy::same_item_push)]
    let mut bmp = Vec::with_capacity(54 + data_size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(54 + data_size as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&(width as i32).to_le_bytes());
    bmp.extend_from_slice(&(height as i32).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&24u16.to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&(data_size as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 16]);
    for y in (0..height).rev() {
        for x in 0..width {
            let pixel = pixels[y * width + x];
            bmp.push((pixel & 0xFF) as u8);
            bmp.push(((pixel >> 8) & 0xFF) as u8);
            bmp.push(((pixel >> 16) & 0xFF) as u8);
        }
        bmp.extend(std::iter::repeat_n(0u8, row_pad));
    }
    std::fs::write(path, bmp).unwrap();
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn render_dan_gameplay_frames_at_requested_chart_times() {
    let Ok(chart_path) = std::env::var("TJA_DAN_HOST_CHART") else {
        return;
    };
    let chart_path = PathBuf::from(chart_path);
    if !chart_path.is_file() {
        eprintln!("skipping: {} is not a file", chart_path.display());
        return;
    }
    let workspace = workspace();
    let skin = std::env::var_os("TJA_DAN_HOST_SKIN")
        .map(PathBuf::from)
        .or_else(|| {
            let candidate = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join("System")
                .join("Open-World Memories");
            candidate
                .join("SkinConfig.ini")
                .is_file()
                .then_some(candidate)
        })
        .unwrap_or_else(|| workspace.join("app/src/main/assets/skins/jpn-nijiiro"));
    if !skin.join("SkinConfig.ini").is_file() {
        eprintln!(
            "skipped: no gameplay skin (set TJA_DAN_HOST_SKIN or TJAPOCKET_PC_REFERENCE_DIR)"
        );
        return;
    }
    let output = std::env::var_os("TJA_DAN_HOST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("tjapocket-dan-host-frames"));
    let times: Vec<f64> = {
        let mut times: Vec<f64> = std::env::var("TJA_DAN_HOST_TIMES")
            .unwrap_or_else(|_| "23500,130000,290000".into())
            .split(',')
            .filter_map(|part| part.trim().parse().ok())
            .collect();
        times.sort_by(f64::total_cmp);
        times.dedup();
        times
    };
    let step = std::env::var("TJA_DAN_HOST_STEP_MS")
        .ok()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(1000.0 / 60.0)
        .max(0.5);

    // The device capture runs with the game language set to Japanese,
    // debugBackgroundPreset=Winter and the `P1` nameplate; the host must use
    // the same inputs. The full `Session::render` path also draws the seasonal
    // dojo background, background actors (snow), dancer and character layers
    // that the Android shell composites, so the frames are byte comparable.
    let previous_locale = tja_skin::texture::asset_locale();
    tja_skin::texture::set_asset_locale("ja");
    let player_name = std::env::var("TJA_DAN_HOST_PLAYER_NAME").unwrap_or_else(|_| "P1".into());
    tja_skin::set_player_profile(["初心者".into(), "新人".into(), player_name]);

    let chart = std::fs::read(&chart_path).unwrap();
    let layout_path = skin.join("TjaPocketGameplay.ini");
    let layout = std::fs::read_to_string(&layout_path).unwrap_or_default();
    // The dan audio and the song titles resolve relative to the chart file.
    let song_root = chart_path.parent().unwrap_or(std::path::Path::new("."));
    let background = std::env::var("TJA_DAN_HOST_BACKGROUND").unwrap_or_else(|_| "Winter".into());
    let seed = std::env::var("TJA_DAN_HOST_SEED")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(0);
    // Appended last so it wins over any key of the same name in the skin ini.
    let rolls_per_sec = std::env::var("TJA_DAN_HOST_ROLLS_PER_SEC")
        .map(|value| format!("\nuser_rolls_per_sec={}", value.trim()))
        .unwrap_or_default();
    let balloon_hits_per_sec = std::env::var("TJA_DAN_HOST_BALLOON_HITS_PER_SEC")
        .map(|value| format!("\nuser_balloon_hits_per_sec={}", value.trim()))
        .unwrap_or_default();
    let layout = format!(
        "chart_path={}\nsong_root={}\ndebug_background_preset={background}\ndebug_seed={seed}\n{layout}{rolls_per_sec}{balloon_hits_per_sec}",
        chart_path.to_string_lossy().replace('\\', "/"),
        song_root.to_string_lossy().replace('\\', "/")
    );
    let chart_text = tja_core::decode(&chart);
    let mut session = {
        // A dan medley's first song audio is handed to the session directly.
        let first_audio = {
            let song = &tja_core::parse_with(
                &chart_text,
                tja_core::ParseOptions::new(&chart_path.to_string_lossy()),
            )
            .expect("dan chart parses")
            .courses
            .iter()
            .find(|course| course.course.is_dan())
            .and_then(|course| course.dan_songs.first())
            .map(|song| song.file_name.clone())
            .unwrap_or_default();
            let audio_path = song_root.join(song);
            std::fs::read(&audio_path)
                .ok()
                .and_then(|bytes| tja_audio::decode_owned_audio(bytes).ok())
        };
        Session::new_with_skin_course_options(
            &chart_text,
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
        .expect("dan session")
    };
    assert_eq!(
        session.render_snapshot(1920, 1080).course_index,
        5,
        "dan course is rendered as course 5"
    );
    std::fs::create_dir_all(&output).unwrap();

    const STEP_WIDTH: usize = 160;
    const STEP_HEIGHT: usize = 90;
    let mut step_pixels = vec![0u32; STEP_WIDTH * STEP_HEIGHT];
    let mut clock = 0.0f64;
    for time in times {
        // The device capture plays at 60fps and then calls
        // `nativeSetDebugChartMs(target)`; `Session::set_debug_chart_ms` is
        // the same path. Step the session at frame-sized advances so the dan
        // gauge/rainbow counters accumulate the same elapsed time, then snap
        // to the exact requested chart millisecond and render the complete
        // frame (background + actors + lane + HUD) at 1920x1080.
        while clock + step <= time {
            clock += step;
            session.set_debug_chart_ms(Some(clock));
            session.render(&mut step_pixels, STEP_WIDTH, STEP_HEIGHT);
        }
        session.set_debug_chart_ms(Some(time));
        clock = time;
        let snapshot = session.render_snapshot(1920, 1080);
        assert!(
            (snapshot.t - time).abs() < 0.001,
            "host frame is at {} instead of the requested {}",
            snapshot.t,
            time
        );
        if snapshot.dan_segment_count > 0 {
            assert!(
                !snapshot.result.dan_exam_results.is_empty(),
                "the dan chart exposes exam rows at {:.0}ms",
                time
            );
        }
        let mut pixels = vec![0u32; 1920 * 1080];
        session.render(&mut pixels, 1920, 1080);
        assert!(pixels.iter().any(|pixel| *pixel != 0));
        let path = output.join(format!("host-dan-{time:09.0}ms.bmp"));
        write_bmp(&path, &pixels, 1920, 1080);
        let meta = format!(
            "{{\"frame\":\"{}\",\"chart\":\"{}\",\"skin\":\"{}\",\"requestedMs\":{},\"chartMs\":{},\"segment\":{},\"segmentMs\":{},\"score\":{},\"combo\":{},\"exams\":[{}]}}\n",
            path.file_name().unwrap().to_string_lossy(),
            chart_path.to_string_lossy().replace('\\', "/"),
            skin.to_string_lossy().replace('\\', "/"),
            time,
            snapshot.t,
            snapshot.dan_current_segment,
            snapshot.dan_segment_elapsed_ms,
            session.score(),
            session.combo(),
            snapshot
                .result
                .dan_exam_results
                .iter()
                .map(|exam| format!(
                    "{{\"slot\":{},\"song\":{},\"value\":{:.3},\"status\":{}}}",
                    exam.exam.slot,
                    exam.song_index,
                    exam.value,
                    match exam.status {
                        tja_core::DanExamStatus::Failure => 0,
                        tja_core::DanExamStatus::Success => 1,
                        tja_core::DanExamStatus::BetterSuccess => 2,
                    }
                ))
                .collect::<Vec<_>>()
                .join(",")
        );
        std::fs::write(output.join(format!("host-dan-{time:09.0}ms.json")), meta).unwrap();
    }
    tja_skin::texture::set_asset_locale(&previous_locale);
}
