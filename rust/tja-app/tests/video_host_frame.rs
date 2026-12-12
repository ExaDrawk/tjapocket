//! Host renderer for a normal song that has a BGMOVIE, to pair with a device capture by chart time.
//!
//! Point `TJA_VIDEO_HOST_CHART` at a chart whose folder holds its video and WAVE, and set
//! `TJA_VIDEO_HOST_SKIN`. Optional:
//! - `TJA_VIDEO_HOST_TIMES`  comma separated chart milliseconds (default `3000,6000,9000`)
//! - `TJA_VIDEO_HOST_OUTPUT` output directory (default `build/video-host-frame`)
//! - `TJA_VIDEO_HOST_CLIP`   ClipDispType (default 3, background and window)
//!
//! The video is decoded by the same `tja-video` player the app uses (`video` feature), and the frame
//! is the production `Session::render` path. Skipped when the chart is unset or missing.

use std::path::{Path, PathBuf};

use tja_app::Session;

fn write_bmp(path: &Path, pixels: &[u32], width: usize, height: usize) {
    let row_pad = (4 - (width * 3) % 4) % 4;
    let data_size = (width * 3 + row_pad) * height;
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

#[test]
fn render_a_bgmovie_frame_at_requested_chart_times() {
    let Ok(chart_path) = std::env::var("TJA_VIDEO_HOST_CHART") else {
        return;
    };
    let chart_path = PathBuf::from(chart_path);
    if !chart_path.is_file() {
        eprintln!("skipping: {} is not a file", chart_path.display());
        return;
    }
    let skin = PathBuf::from(std::env::var("TJA_VIDEO_HOST_SKIN").expect("TJA_VIDEO_HOST_SKIN"));
    let output = std::env::var_os("TJA_VIDEO_HOST_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("build/video-host-frame"));
    let clip = std::env::var("TJA_VIDEO_HOST_CLIP").unwrap_or_else(|_| "3".into());
    let times: Vec<f64> = std::env::var("TJA_VIDEO_HOST_TIMES")
        .unwrap_or_else(|_| "3000,6000,9000".into())
        .split(',')
        .filter_map(|part| part.trim().parse().ok())
        .collect();

    let chart = std::fs::read(&chart_path).unwrap();
    let chart_text = tja_core::decode(&chart);
    let song_root = chart_path.parent().unwrap_or(Path::new("."));
    let layout_path = skin.join("TjaPocketGameplay.ini");
    let layout = std::fs::read_to_string(&layout_path).unwrap_or_default();
    let layout = format!(
        "chart_path={}\nsong_root={}\nuser_movie_display=1\nuser_movie_clip={clip}\nuser_movie_alpha=100\n{layout}",
        chart_path.to_string_lossy().replace('\\', "/"),
        song_root.to_string_lossy().replace('\\', "/")
    );
    let audio = {
        let song = tja_core::parse_with(
            &chart_text,
            tja_core::ParseOptions::new(&chart_path.to_string_lossy()),
        )
        .expect("chart parses");
        let wave = song.wave.clone().unwrap_or_default();
        std::fs::read(song_root.join(&wave))
            .ok()
            .and_then(|bytes| tja_audio::decode_owned_audio(bytes).ok())
    };
    let mut session = Session::new_with_skin_course_options(
        &chart_text,
        &layout,
        audio,
        None,
        None,
        0.0,
        Some(&skin),
        true,
        Some(0),
        None,
    )
    .expect("session");
    std::fs::create_dir_all(&output).unwrap();
    let mut renderer = tja_app::session::GameplayRenderer::new(Some(&skin));

    const STEP_WIDTH: usize = 160;
    const STEP_HEIGHT: usize = 90;
    let mut step_pixels = vec![0u32; STEP_WIDTH * STEP_HEIGHT];
    let mut clock = 0.0f64;
    for time in times {
        while clock + 16.6667 <= time {
            clock += 16.6667;
            session.set_debug_chart_ms(Some(clock));
            session.render(&mut step_pixels, STEP_WIDTH, STEP_HEIGHT);
        }
        session.set_debug_chart_ms(Some(time));
        clock = time;
        // The decoder runs on its own thread: give it time to have the picture at this chart time
        // (the clock is pinned, so the retry does not move the frame).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let snapshot = loop {
            let snapshot = session.render_snapshot(1920, 1080);
            let frame_ts = snapshot
                .video
                .as_ref()
                .and_then(|v| v.frame.as_ref())
                .map(|f| f.timestamp_ms);
            let position = time - 1000.0;
            let ready = frame_ts.is_none_or(|ts| (ts - position).abs() <= 34.0);
            if ready || std::time::Instant::now() >= deadline {
                break snapshot;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        let mut pixels = vec![0u32; 1920 * 1080];
        renderer.render(&mut pixels, 1920, 1080, &snapshot);
        let path = output.join(format!("host-video-{time:09.0}ms.bmp"));
        write_bmp(&path, &pixels, 1920, 1080);
        let video = snapshot
            .video
            .as_ref()
            .and_then(|v| v.frame.as_ref())
            .map(|f| format!("{}@{}x{}", f.timestamp_ms, f.width, f.height))
            .unwrap_or_else(|| "none".into());
        let meta = format!(
            "{{\"frame\":\"{}\",\"chartMs\":{},\"video\":\"{}\",\"layer\":{}}}\n",
            path.file_name().unwrap().to_string_lossy(),
            snapshot.t,
            video,
            snapshot.video.map(|v| v.layer).unwrap_or(false)
        );
        use std::io::Write;
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(output.join("host-video-frames.jsonl"))
            .unwrap();
        log.write_all(meta.as_bytes()).unwrap();
        println!("{meta}");
    }
}
