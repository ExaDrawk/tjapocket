//! CPU vs GPU parity of the real Open-World Memories `dan_select` screen and
//! its drawing breakdown, at one settled frame.
//!
//! The Lua stage draws into a 1920x1080 logical frame. The same frame is drawn
//! twice in the same world state: once into a pixel buffer (CPU) and once into
//! the wgpu recorder (GPU), then the two are compared. Skipped when the skin is
//! not present. The setup follows tja-lua's `dan_select_skin.rs` harness.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_lua::api::input::{InputFrame, InputState, Pad, PadSet};
use tja_lua::{Env, ModuleRegistry, World};
use tja_render::gpu::GpuFrameRecorder;
use tja_render::Frame;
use tja_render_gpu::GpuRenderer;

const W: usize = 1920;
const H: usize = 1080;
/// Frame of the parity check: after the menu's fly-in (about two seconds at 60 fps).
const CHECK_FRAME: usize = 130;

/// Absolute path without the Windows `\\?\` prefix: the Lua sandbox rejects
/// `..` components, and a `\\?\` prefix would put a `?` into the module search
/// pattern.
fn clean(path: &Path) -> Option<PathBuf> {
    let canonical = std::fs::canonicalize(path).ok()?;
    let text = canonical.to_string_lossy();
    Some(PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)))
}

fn owm_layout() -> Option<(PathBuf, PathBuf, PathBuf)> {
    let root = clean(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    )?;
    let mut bases = vec![root.join("OpenTaiko/OpenTaiko")];
    if let Some(reference) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR") {
        bases.push(PathBuf::from(reference));
    }
    for base in bases {
        let skin = base.join("System/Open-World Memories");
        let global = base.join("Global");
        let songs = base.join("Songs");
        if skin.join("Modules/Stages/dan_select/Script.lua").is_file() && global.is_dir() {
            return Some((
                clean(&skin)?,
                clean(&global)?,
                clean(&songs).unwrap_or(songs),
            ));
        }
    }
    None
}

fn compare(cpu: &[u32], gpu: &[u32]) -> (usize, i32, usize) {
    let mut over = 0;
    let mut max = 0;
    let mut mask = 0;
    for (a, b) in cpu.iter().zip(gpu) {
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
    (over, max, mask)
}

#[test]
fn owm_dan_select_matches_on_cpu_and_gpu() {
    let Some((skin, global, songs)) = owm_layout() else {
        eprintln!("OWM skin not found; skipping");
        return;
    };
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let mut env = Env::new(skin.clone());
    env.global_dir = Some(global.clone());
    env.resolution = (W as u32, H as u32);
    env.lang = "ja".to_string();
    let config = tja_skin::SkinConfig::load(&skin).unwrap_or_default();
    let world: Rc<World> = World::new(env);
    tja_lua::api::nameplate::install_skin_nameplate(&world, &skin, &config);
    if songs.is_dir() {
        let report = tja_library::SongIndex::scan(&songs);
        world
            .state::<tja_lua::api::songs::SongLibrary>()
            .set_index(&songs, &report);
    }
    tja_skin::set_player_profile(["初段".into(), "新人".into(), "P1".into()]);
    let config_store = world.state::<tja_lua::api::config::ConfigStore>();
    config_store.set_language("ja");
    config_store.set_auto_status(0, true);
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let stage = registry
        .stage("dan_select", false)
        .expect("dan_select is a stage of the skin");
    stage.borrow_mut().activate();
    registry.propagate_after_song_enum();

    // One draw feeds both outputs (a tee frame), so load or timing cannot
    // change the two sides between draws.
    let mut pixels = vec![0u32; W * H];
    let mut recorder = GpuFrameRecorder::new(W, H);
    for index in 0..=CHECK_FRAME {
        world.state::<InputState>().begin_frame(InputFrame {
            held: PadSet::default(),
            ..Default::default()
        });
        world.set_time(index as i64 * 16, 1.0 / 60.0);
        if index != CHECK_FRAME {
            let mut frame = Frame::new(&mut pixels, W, H);
            world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
        }
    }
    {
        let mut frame = Frame::new_gpu_tee(&mut recorder, &mut pixels, W, H, 0.0, 0.0);
        world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
    }
    let cpu = pixels.clone();
    let report = world.state::<tja_lua::profile::DrawProfile>().take();
    let ms = |time: std::time::Duration| time.as_secs_f64() * 1000.0;
    eprintln!(
        "cpu frame: texture_ms={:.2} texture_calls={} text_ms={:.2} text_calls={} bake_ms={:.2} bake_calls={} crashed={} nonzero={}",
        ms(report.texture.0),
        report.texture.1,
        ms(report.text.0),
        report.text.1,
        ms(report.bake.0),
        report.bake.1,
        stage.borrow().is_crashed(),
        cpu.iter().filter(|p| **p != 0).count(),
    );
    eprintln!("gpu frame: {:?}", recorder.summary());
    let gpu = renderer.render(&recorder);
    let (over, max, mask) = compare(&cpu, &gpu);
    eprintln!("parity: over8={over} max={max} mask={mask}");
    // Is the difference a half-pixel offset? Compare the GPU frame shifted by one pixel.
    for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
        let gpu_ref = &gpu;
        let shifted: Vec<u32> = (0..H)
            .flat_map(|y| {
                (0..W).map(move |x| {
                    let sx = (x as i32 + dx).clamp(0, W as i32 - 1) as usize;
                    let sy = (y as i32 + dy).clamp(0, H as i32 - 1) as usize;
                    gpu_ref[sy * W + sx]
                })
            })
            .collect();
        let (over, _, _) = compare(&cpu, &shifted);
        eprintln!("  gpu shifted by ({dx}, {dy}): over8={over}");
    }
    save_frames("dan-select", &cpu, &gpu);
    assert_eq!(mask, 0, "structural alpha mismatch");
    // Texel-boundary sampling differs by design: the CPU rasterizer has
    // specialised span paths and truncates `u * sw`, the GPU samples through
    // hardware interpolation. Position, shape and presence (the alpha mask)
    // match; at most 2% of pixels may differ in colour by one boundary texel.
    assert!(over * 50 < W * H, "too many pixels over tolerance {over}");

    // Confirmation screen: a decide press opens it, then it settles.
    let mut time = CHECK_FRAME;
    for index in 0..90 {
        time += 1;
        let mut pressed = PadSet::default();
        if index == 0 {
            pressed.insert(Pad::DECIDE);
        }
        world.state::<InputState>().begin_frame(InputFrame {
            held: PadSet::default(),
            pressed,
            ..Default::default()
        });
        world.set_time(time as i64 * 16, 1.0 / 60.0);
        let mut frame = Frame::new(&mut pixels, W, H);
        world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
    }
    recorder.clear();
    {
        let mut frame = Frame::new_gpu_tee(&mut recorder, &mut pixels, W, H, 0.0, 0.0);
        world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
    }
    let cpu = pixels.clone();
    eprintln!("gpu confirm frame: {:?}", recorder.summary());
    let gpu = renderer.render(&recorder);
    let (over, max, mask) = compare(&cpu, &gpu);
    eprintln!("confirm parity: over8={over} max={max} mask={mask}");
    save_frames("dan-confirm", &cpu, &gpu);
    assert_eq!(mask, 0, "confirm: structural alpha mismatch");
    assert!(
        over * 50 < W * H,
        "confirm: too many pixels over tolerance {over}"
    );
}

/// Writes the CPU frame, the GPU frame and the per-pixel difference when
/// TJA_GPU_OUT names a folder (the output directory).
fn save_frames(name: &str, cpu: &[u32], gpu: &[u32]) {
    let Some(dir) = std::env::var_os("TJA_GPU_OUT").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    let write = |suffix: &str, pixels: &[u32]| {
        let file = std::fs::File::create(dir.join(format!("{name}-{suffix}.png"))).unwrap();
        let mut encoder = png::Encoder::new(file, W as u32, H as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let rgba: Vec<u8> = pixels
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255])
            .collect();
        writer.write_image_data(&rgba).unwrap();
    };
    write("cpu", cpu);
    write("gpu", gpu);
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
    write("diff", &diff);
}
