//! Render result-screen probe frames for a skin directory. Outputs, not goldens.
use std::{fs, path::Path, path::PathBuf};
use tja_core::PlayResultTja;
use tja_render::Frame;
use tja_skin::ResultSkin;

fn save(root: &Path, name: &str, pixels: &[u32], width: usize, height: usize, elapsed: f64) {
    let bytes: Vec<_> = pixels
        .iter()
        .flat_map(|pixel| {
            [
                (pixel >> 16) as u8,
                (pixel >> 8) as u8,
                *pixel as u8,
                (pixel >> 24) as u8,
            ]
        })
        .collect();
    let file = fs::File::create(root.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&bytes)
        .unwrap();
    fs::write(
        root.join(format!("{name}.json")),
        format!("{{\"scene_id\":\"result\",\"scene_elapsed_ms\":{elapsed},\"visual_pass\":false,\"reference_binary_equivalence_verified\":false,\"role\":\"host-output-not-golden\"}}\n"),
    )
    .unwrap();
}

fn main() {
    let root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/src/main/assets/skins/jpn-nijiiro")
        });
    let output = std::env::args()
        .nth(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/result-probe")
        });
    fs::create_dir_all(&output).unwrap();

    let mut skin = ResultSkin::load(&root).unwrap();
    let mut result = PlayResultTja {
        regular: Default::default(),
        dan_notes_total: 0,
        rank_ceiling: 1_000_000,
        score: 1202820,
        perfect: 999,
        good: 0,
        bad: 0,
        roll_hits: 12,
        mine: 0,
        mine_avoid: 0,
        max_combo: 999,
        gauge: 100.0,
        adlib: 0,
        cleared: true,
        total_notes: 1011,
        branch: 0,
        full_combo: true,
        all_perfect: false,
        dan_song_results: Vec::new(),
        dan_exam_results: Vec::new(),
        dan_failed_segment: -1,
        dan_failure_song_title: None,
        dan_song_reached: None,
        dan_overall_status: None,
        tower_failed: false,
        tower_lives_remaining: -1,
        tower_lives_max: -1,
    };
    if std::env::args().any(|arg| arg == "--failed") {
        result.score = 0;
        result.perfect = 0;
        result.bad = 453;
        result.max_combo = 0;
        result.gauge = 0.0;
        result.cleared = false;
        result.full_combo = false;
    }
    let profile = std::env::args().any(|arg| arg == "--profile");
    let (width, height) = (1280usize, 720usize);
    let mut pixels = vec![0u32; width * height];
    let cold_start = std::time::Instant::now();
    skin.draw(
        &mut Frame::new(&mut pixels, width, height),
        1.0,
        &result,
        "まだせいったま2000",
        if std::env::args().any(|arg| arg == "--course5") {
            5
        } else {
            1
        },
        5,
        3000.0,
        false,
        None,
        0,
        0,
    );
    println!(
        "{{\"first_draw_ms\":{}}}",
        cold_start.elapsed().as_secs_f64() * 1000.0
    );
    if std::env::args().any(|arg| arg == "--failed-variant-cost") {
        let mut failed = result.clone();
        failed.score = 0;
        failed.perfect = 0;
        failed.bad = 453;
        failed.max_combo = 0;
        failed.gauge = 0.0;
        failed.cleared = false;
        failed.full_combo = false;
        let failed_start = std::time::Instant::now();
        skin.draw(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            &failed,
            "まだせいったま2000",
            1,
            5,
            3000.0,
            false,
            None,
            0,
            0,
        );
        println!(
            "{{\"failed_after_clear_ms:{}}}",
            failed_start.elapsed().as_secs_f64() * 1000.0
        );
    }
    for ms in [3000.0, 13700.0, 20000.0] {
        skin.draw(
            &mut Frame::new(&mut pixels, width, height),
            1.0,
            &result,
            "まだせいったま2000",
            1,
            5,
            ms,
            false,
            None,
            0,
            0,
        );
        save(
            &output,
            &format!("result-{}", ms as i32),
            &pixels,
            width,
            height,
            ms,
        );
        if profile {
            let mut times = Vec::with_capacity(128);
            for index in 0..128 {
                let start = std::time::Instant::now();
                skin.draw(
                    &mut Frame::new(&mut pixels, width, height),
                    1.0,
                    &result,
                    "まだせいったま2000",
                    1,
                    5,
                    ms + index as f64 * 1000.0 / 60.0,
                    false,
                    None,
                    0,
                    0,
                );
                std::hint::black_box(&pixels);
                times.push(start.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{{\"phase_ms\":{ms},\"mean_ms\":{},\"p95_ms\":{},\"frames\":128}}",
                times.iter().sum::<f64>() / times.len() as f64,
                times[121]
            );
        }
    }
    println!("Result probe frames: {}", output.display());
}
