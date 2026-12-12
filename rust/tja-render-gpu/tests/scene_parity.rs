//! CPU vs GPU parity for real gameplay skins: the same drawing sequence is
//! replayed through the rasterizer and the recorded wgpu path.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_render::gpu::GpuFrameRecorder;
use tja_render::{Frame, GameplayLayout, NoteDraw, SceneState};
use tja_render_gpu::GpuRenderer;
use tja_skin::GameSkin;

fn skin_root(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets")
        .join(relative)
}

fn write_png(path: &Path, pixels: &[u32], width: usize, height: usize) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255])
        .collect();
    writer.write_image_data(&rgba).unwrap();
}

/// Writes the CPU frame, the GPU frame and the per-pixel difference when
/// TJA_GPU_OUT names a folder (the output directory).
fn save_frames(name: &str, cpu: &[u32], gpu: &[u32], width: usize, height: usize) {
    let Some(dir) = std::env::var_os("TJA_GPU_OUT").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    write_png(&dir.join(format!("{name}-cpu.png")), cpu, width, height);
    write_png(&dir.join(format!("{name}-gpu.png")), gpu, width, height);
    let diff: Vec<u32> = cpu
        .iter()
        .zip(gpu)
        .map(|(a, b)| {
            let channel = |a: u32, b: u32| {
                ((a & 255) as i32 - (b & 255) as i32)
                    .unsigned_abs()
                    .min(255)
            };
            let d = channel(a >> 24, b >> 24)
                .max(channel((a >> 16) & 255, (b >> 16) & 255))
                .max(channel((a >> 8) & 255, (b >> 8) & 255))
                .max(channel(a & 255, b & 255));
            (0xFF00_0000) | (d << 16) | (d << 8) | d
        })
        .collect();
    write_png(&dir.join(format!("{name}-diff.png")), &diff, width, height);
}

fn scene() -> SceneState {
    let mut scene = SceneState::empty();
    scene.combo = 123;
    scene.score = 1_234_567;
    scene.gauge = 42.5;
    scene.notes = vec![
        NoteDraw {
            x: 520.0,
            y: 300.0,
            radius: 40.0,
            don: true,
        },
        NoteDraw {
            x: 540.0,
            y: 420.0,
            radius: 36.0,
            don: false,
        },
    ];
    scene.bars = vec![500.0, 620.0];
    scene.bar_velocities = vec![300.0, 300.0];
    scene.branch_bars = vec![false, false];
    scene.combo_animation = tja_render::ComboAnimationFrame {
        bounce_tick: 4,
        effect_tick: 8,
    };
    scene
}

fn draw_scene(
    skin: &mut GameSkin,
    frame: &mut Frame,
    layout: &GameplayLayout,
    scene: &SceneState,
    course: i32,
) {
    let gs = 2.0 / 3.0;
    skin.draw_gameplay_static_foreground(frame, layout, gs, "Song", "Genre", course, false);
    skin.draw_gameplay_taiko_foreground(frame, gs, course, false);
    skin.draw_gameplay_taiko_labels(frame, gs, course, false);
    skin.draw_gameplay_characters(frame, gs, 1234.0, scene.gauge, false, 120.0, false);
    skin.visit_lane_underlay_sprites_with_branch(false, 0.0, [0; 3], gs, course, None, |command| {
        skin.draw_gameplay_sprite(frame, command)
    });
    skin.visit_gauge_with_perfect(scene.gauge, 1234.0, gs, 12, 100, |command| {
        skin.draw_gameplay_sprite(frame, command)
    });
    skin.draw_judge_frame(frame, 960.0 * gs, 540.0 * gs, gs);
    tja_render::draw_gameplay(frame, layout, scene);
    let mut timings = [0u64; 4];
    skin.draw_gameplay_dynamic_with_timing(
        frame,
        layout,
        scene,
        gs,
        None,
        false,
        false,
        false,
        &mut timings,
    );
}

fn compare(cpu: &[u32], gpu: &[u32], width: usize) -> (usize, i32, usize, usize) {
    let mut over = 0;
    let mut max = 0;
    let mut mask = 0;
    let mut exact = 0;
    for (index, (a, b)) in cpu.iter().zip(gpu).enumerate() {
        if a == b {
            exact += 1;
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
            eprintln!(
                "  diff at ({}, {}): cpu={:08x} gpu={:08x}",
                index % width,
                index / width,
                a,
                b
            );
        }
        if (ca[0] == 0) != (cb[0] == 0) {
            mask += 1;
        }
    }
    (over, max, mask, exact)
}

fn parity(name: &str, relative: &str, course: i32) {
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping {name}");
        return;
    };
    let root = skin_root(relative);
    if !root.is_dir() {
        eprintln!("skip: {name} skin is not present");
        return;
    }
    let mut cpu_skin = GameSkin::load(&root).unwrap_or_else(|error| panic!("{name}: {error}"));
    let mut gpu_skin = GameSkin::load(&root).unwrap_or_else(|error| panic!("{name}: {error}"));
    let (w, h) = (1280usize, 720usize);
    let layout = GameplayLayout::default().scaled(2.0 / 3.0);
    let scene = scene();
    let mut cpu_pixels = vec![0u32; w * h];
    let mut recorder = GpuFrameRecorder::new(w, h);
    {
        let mut cpu = Frame::new(&mut cpu_pixels, w, h);
        draw_scene(&mut cpu_skin, &mut cpu, &layout, &scene, course);
    }
    {
        let mut gpu = Frame::new_gpu(&mut recorder, 0.0, 0.0);
        draw_scene(&mut gpu_skin, &mut gpu, &layout, &scene, course);
    }
    let gpu_pixels = renderer.render(&recorder);
    save_frames(&relative.replace('/', "-"), &cpu_pixels, &gpu_pixels, w, h);
    let (over, max, mask, exact) = compare(&cpu_pixels, &gpu_pixels, w);
    let total = w * h;
    eprintln!(
        "{name}: draws={} exact={:.2}% over8={} ({:.2}%) mask={} max={max}",
        recorder.draws.len(),
        exact as f64 * 100.0 / total as f64,
        over,
        over as f64 * 100.0 / total as f64,
        mask
    );
    assert!(
        mask * 1000 < total,
        "{name}: structural alpha mismatch {mask}"
    );
    assert!(
        over * 20 < total,
        "{name}: too many pixels over tolerance {over}"
    );
}

#[test]
fn pocket_simple_normal_gameplay_matches() {
    parity("pocket-simple", "skins/pocket-simple", 2);
}

#[test]
fn nijiiro_dan_gameplay_matches() {
    parity("jpn-nijiiro dan", "skins/jpn-nijiiro", 5);
}

#[test]
fn open_world_dan_gameplay_matches() {
    parity("open-taiko dan", "open-taiko", 5);
}
