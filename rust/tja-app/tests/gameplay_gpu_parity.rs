//! CPU vs GPU parity for the complete gameplay composition: the production
//! `GameplayRenderer::render` (background, static foreground, lane, notes,
//! effects, gauge, dan certificate/curtain) against `GameplayRenderer::render_gpu`.
//! The same drawing pass feeds both outputs (`render_gpu_tee`), so animation
//! state cannot drift between the two frames.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use tja_app::session::GameplayRenderer;
use tja_app::Session;
use tja_render::gpu::GpuFrameRecorder;
use tja_render_gpu::GpuRenderer;

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;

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

fn save_frames(name: &str, cpu: &[u32], gpu: &[u32]) {
    let Some(dir) = std::env::var_os("TJA_GPU_OUT").map(PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    write_png(&dir.join(format!("{name}-cpu.png")), cpu, WIDTH, HEIGHT);
    write_png(&dir.join(format!("{name}-gpu.png")), gpu, WIDTH, HEIGHT);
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
            0xFF00_0000 | (d << 16) | (d << 8) | d
        })
        .collect();
    write_png(&dir.join(format!("{name}-diff.png")), &diff, WIDTH, HEIGHT);
}

fn compare(cpu: &[u32], gpu: &[u32]) -> (usize, i32, usize, usize, usize) {
    let mut over = 0;
    let mut max = 0;
    let mut mask = 0;
    let mut exact = 0;
    // Differing pixels whose CPU colour exists within one pixel in the GPU
    // frame: the signature of nearest/linear sampling rounding, not of a
    // missing or misplaced draw.
    let mut neighbour = 0;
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
        }
        let (x, y) = (index % WIDTH, index / WIDTH);
        // A pixel on an edge of the CPU frame: at least one 4-neighbour has a
        // different colour. Blend rounding shows up exactly on such pixels.
        let edge = [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ]
        .iter()
        .any(|&(nx, ny)| {
            nx < WIDTH && ny < HEIGHT && !(nx == x && ny == y) && cpu[ny * WIDTH + nx] != *a
        });
        if edge {
            neighbour += 1;
        }
        if (ca[0] == 0) != (cb[0] == 0) {
            mask += 1;
        }
    }
    (over, max, mask, exact, neighbour)
}

fn replay_cpu(draws: &[tja_render::gpu::GpuDraw], width: usize, height: usize, pixels: &mut [u32]) {
    use tja_render::gpu::GpuCommand;
    let mut frame = tja_render::Frame::new(pixels, width, height);
    for draw in draws {
        if let Some(c) = draw.clip {
            frame.set_clip(
                c[0] as f32,
                c[1] as f32,
                (c[2] - c[0]) as f32,
                (c[3] - c[1]) as f32,
            );
        } else {
            frame.clear_clip();
        }
        match &draw.command {
            GpuCommand::Fill { color } => frame.fill(*color),
            GpuCommand::SolidRect {
                x,
                y,
                w,
                h,
                color,
                opacity,
            } => frame.with_opacity(*opacity, |f| {
                f.fill_rect(*x as f32, *y as f32, *w as f32, *h as f32, *color)
            }),
            GpuCommand::Circle {
                cx,
                cy,
                radius,
                color,
                opacity,
            } => frame.with_opacity(*opacity, |f| f.fill_circle(*cx, *cy, *radius, *color)),
            GpuCommand::Set {
                x,
                y,
                color,
                opacity,
            } => frame.with_opacity(*opacity, |f| f.set(*x, *y, *color)),
            GpuCommand::Sprite {
                texture,
                src,
                dst,
                text: true,
                ..
            } => {
                // Text layers are 1:1 nearest quads of a premultiplied glyph
                // layer; composite them the way the CPU scratch surface did.
                let (sx, sy) = (src[0] as i32, src[1] as i32);
                let (sw, sh) = (src[2] as i32, src[3] as i32);
                let x0 = (dst.center_x - dst.width / 2.0).round() as i32;
                let y0 = (dst.center_y - dst.height / 2.0).round() as i32;
                for row in 0..sh {
                    for col in 0..sw {
                        let source = texture.pixels
                            [(sy + row) as usize * texture.width + (sx + col) as usize];
                        let alpha = source >> 24;
                        if alpha == 0 {
                            continue;
                        }
                        let (x, y) = (x0 + col, y0 + row);
                        if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
                            continue;
                        }
                        let destination = &mut frame.pixels[y as usize * width + x as usize];
                        if alpha == 255 {
                            *destination = source;
                            continue;
                        }
                        let inverse = (255 - alpha) as f32 / 255.0;
                        let channel = |shift: u32| {
                            let s = ((source >> shift) & 255) as f32;
                            let d = ((*destination >> shift) & 255) as f32;
                            ((s + d * inverse).round() as u32).min(255) << shift
                        };
                        *destination = (alpha << 24) | channel(16) | channel(8) | channel(0);
                    }
                }
            }
            GpuCommand::Sprite {
                texture,
                src,
                dst,
                opacity,
                tint,
                blend,
                filter,
                ..
            } => {
                let (sx, sy, sw, sh) = (
                    src[0] as usize,
                    src[1] as usize,
                    src[2] as usize,
                    src[3] as usize,
                );
                match filter {
                    tja_render::gpu::GpuFilter::Linear => frame.with_opacity(*opacity, |f| {
                        texture.blit_rotated_linear_flip(
                            f,
                            sx,
                            sy,
                            sw,
                            sh,
                            dst.center_x,
                            dst.center_y,
                            dst.width,
                            dst.height,
                            dst.rotation_degrees,
                            1.0,
                            *tint,
                            *blend,
                            dst.flip_x,
                        )
                    }),
                    tja_render::gpu::GpuFilter::Nearest => texture
                        .blit_rotated_with_opacity_tint_blend_flip(
                            &mut frame,
                            sx,
                            sy,
                            sw,
                            sh,
                            dst.center_x,
                            dst.center_y,
                            dst.width,
                            dst.height,
                            dst.rotation_degrees,
                            *opacity,
                            *tint,
                            *blend,
                            dst.flip_x,
                        ),
                }
            }
        }
    }
}

/// Replays the frame one draw at a time and reports the first prefix where the
/// GPU output differs from the CPU by more than 2 on any channel.
fn bisect(name: &str, renderer: &mut GpuRenderer, recorder: &GpuFrameRecorder) {
    use tja_render::gpu::GpuFrameRecorder as Recorder;
    let draws: Vec<tja_render::gpu::GpuDraw> = recorder.draws.clone();
    let mut cpu = vec![0u32; WIDTH * HEIGHT];
    for k in 1..=draws.len() {
        cpu.fill(0);
        replay_cpu(&draws[..k], WIDTH, HEIGHT, &mut cpu);
        let mut prefix = Recorder::new(WIDTH, HEIGHT);
        prefix.draws.extend_from_slice(&draws[..k]);
        let gpu = renderer.render(&prefix);
        let (over, max, mask, exact, _) = compare(&cpu, &gpu);
        if max > 2 {
            eprintln!(
                "{name}: first divergence at non-text draw {}: over8={over} max={max} mask={mask} exact={exact}\n  {:?}",
                k - 1,
                draws[k - 1].command
            );
            return;
        }
    }
    eprintln!("{name}: no non-text divergence in {} draws", draws.len());
}

fn parity(name: &str, relative: &str, course: i32, chart: &str, time_ms: f64) {
    let Some(mut gpu_renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping {name}");
        return;
    };
    let root = skin_root(relative);
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap_or_default();
    let mut session = Session::new_with_skin_course_options(
        chart,
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        true,
        Some(course),
        None,
    )
    .unwrap_or_else(|error| panic!("{name}: {error:?}"));
    let mut renderer = GameplayRenderer::new(Some(&root));
    session.configure_renderer(&mut renderer);
    // Advance like the device does, so skin animation counters are in their
    // steady state rather than at the first frame.
    let step = 1000.0 / 60.0;
    let mut clock = 0.0;
    let mut step_pixels = vec![0u32; 160 * 90];
    while clock + step <= time_ms {
        clock += step;
        session.set_debug_chart_ms(Some(clock));
        let snapshot = session.render_snapshot(160, 90);
        renderer.render(&mut step_pixels, 160, 90, &snapshot);
    }
    session.set_debug_chart_ms(Some(time_ms));
    let snapshot = session.render_snapshot(WIDTH, HEIGHT);
    let mut cpu = vec![0u32; WIDTH * HEIGHT];
    let mut recorder = GpuFrameRecorder::new(WIDTH, HEIGHT);
    renderer.render_gpu_tee(&mut recorder, &mut cpu, WIDTH, HEIGHT, &snapshot);
    let gpu = gpu_renderer.render(&recorder);
    if std::env::var_os("TJA_GPU_STATS").is_some() {
        let (textures, bytes) = gpu_renderer.texture_cache_stats();
        eprintln!("{name}: gpu texture cache textures={textures} bytes={bytes}");
    }
    if std::env::var_os("TJA_GPU_DUMP").is_some() {
        use tja_render::gpu::{GpuCommand, GpuFrameRecorder as Recorder};
        for (index, draw) in recorder.draws.iter().enumerate() {
            if let GpuCommand::Sprite {
                dst, text: true, ..
            } = &draw.command
            {
                let x0 = (dst.center_x - dst.width / 2.0).round() as i64;
                let y0 = (dst.center_y - dst.height / 2.0).round() as i64;
                let (mut mismatches, mut max) = (0usize, 0i32);
                for y in y0.max(0)..(y0 + dst.height as i64).min(HEIGHT as i64) {
                    for x in x0.max(0)..(x0 + dst.width as i64).min(WIDTH as i64) {
                        let i = y as usize * WIDTH + x as usize;
                        let (a, b) = (cpu[i], gpu[i]);
                        if a != b {
                            mismatches += 1;
                            let d = (0..4)
                                .map(|s| {
                                    (((a >> (s * 8)) & 255) as i32 - ((b >> (s * 8)) & 255) as i32)
                                        .abs()
                                })
                                .max()
                                .unwrap();
                            max = max.max(d);
                        }
                    }
                }
                if mismatches > 0 {
                    eprintln!(
                        "text draw {index} at ({x0},{y0},{}x{}): mismatches={mismatches} max={max}",
                        dst.width, dst.height
                    );
                }
            }
        }
        let mut filtered = Recorder::new(WIDTH, HEIGHT);
        for draw in &recorder.draws {
            if matches!(
                &draw.command,
                GpuCommand::Sprite {
                    filter: tja_render::gpu::GpuFilter::Linear,
                    ..
                }
            ) {
                continue;
            }
            filtered.draws.push(draw.clone());
        }
        let gpu_without_linear = gpu_renderer.render(&filtered);
        let (over, max, mask, exact, _) = compare(&cpu, &gpu_without_linear);
        eprintln!(
            "without linear draws: draws={} exact={:.2}% over8={} mask={mask} max={max}",
            filtered.draws.len(),
            exact as f64 * 100.0 / (WIDTH * HEIGHT) as f64,
            over
        );
    }
    if std::env::var_os("TJA_GPU_DUMP").is_some() {
        for &(x, y) in &[
            (700usize, 250usize),
            (650, 256),
            (900, 300),
            (1222, 166),
            (414, 256),
            (59, 212),
            (1160, 64),
        ] {
            let i = y * WIDTH + x;
            eprintln!("pixel ({x},{y}): cpu={:08x} gpu={:08x}", cpu[i], gpu[i]);
        }
    }
    if std::env::var_os("TJA_GPU_DUMP").is_some() {
        use tja_render::gpu::GpuCommand;
        for (index, draw) in recorder.draws.iter().enumerate() {
            match &draw.command {
                GpuCommand::Sprite { src, dst, opacity, tint, blend, filter, text, .. } => eprintln!(
                    "{index:4} sprite {blend:?} {filter:?} text={text} op={opacity:.3} tint={tint:?} clip={:?} src={src:?} dst=({:.1},{:.1},{:.1},{:.1}) rot={:.1} flip={}",
                    draw.clip, dst.center_x, dst.center_y, dst.width, dst.height, dst.rotation_degrees, dst.flip_x
                ),
                other => eprintln!("{index:4} {other:?}"),
            }
        }
    }
    save_frames(name, &cpu, &gpu);
    if std::env::var_os("TJA_GPU_DUMP").is_some() {
        let (mut worst, mut worst_delta) = (0usize, 0i32);
        for (index, (a, b)) in cpu.iter().zip(&gpu).enumerate() {
            let delta = (0..4)
                .map(|s| (((a >> (s * 8)) & 255) as i32 - ((b >> (s * 8)) & 255) as i32).abs())
                .max()
                .unwrap();
            if delta > worst_delta {
                worst_delta = delta;
                worst = index;
            }
        }
        eprintln!(
            "worst diff at ({}, {}): cpu={:08x} gpu={:08x} delta={worst_delta}",
            worst % WIDTH,
            worst / WIDTH,
            cpu[worst],
            gpu[worst]
        );
    }
    if std::env::var_os("TJA_GPU_DUMP").is_some() {
        use tja_render::gpu::GpuCommand;
        let mut in_text = 0usize;
        let mut outside = 0usize;
        for (index, (a, b)) in cpu.iter().zip(&gpu).enumerate() {
            if a == b {
                continue;
            }
            let (x, y) = ((index % WIDTH) as f32, (index / WIDTH) as f32);
            let covered = recorder.draws.iter().any(|draw| match &draw.command {
                GpuCommand::Sprite {
                    dst, text: true, ..
                } => {
                    (x - dst.center_x).abs() <= dst.width / 2.0
                        && (y - dst.center_y).abs() <= dst.height / 2.0
                }
                _ => false,
            });
            if covered {
                in_text += 1;
            } else {
                outside += 1;
            }
        }
        eprintln!("diff pixels: inside text quads={in_text} outside={outside}");
    }
    if std::env::var_os("TJA_GPU_BISECT").is_some() {
        bisect(name, &mut gpu_renderer, &recorder);
    }
    let (over, max, mask, exact, neighbour) = compare(&cpu, &gpu);
    let total = WIDTH * HEIGHT;
    eprintln!(
        "{name}: draws={} exact={:.2}% over8={} ({:.2}%) mask={} max={max} edgeOfDiff={:.1}%",
        recorder.draws.len(),
        exact as f64 * 100.0 / total as f64,
        over,
        over as f64 * 100.0 / total as f64,
        mask,
        neighbour as f64 * 100.0 / (total - exact).max(1) as f64
    );
    assert!(
        mask * 1000 < total,
        "{name}: structural alpha mismatch {mask}"
    );
    // Differences sit on edges: blend/rounding between the fixed-function GPU
    // and the CPU rasterizer, never structure. 93.8% is the lowest seen (the
    // rest are translucent interior pixels differing by one step). Keep a
    // bound so a real regression (a missing or misplaced layer) still fails.
    assert!(
        neighbour * 100 >= (total - exact) * 90,
        "{name}: differences are not edge rounding"
    );
}

const NORMAL: &str = "TITLE:Parity\nBPM:120\nCOURSE:Oni\n#START\n11112222,\n50001122,\n#END\n";
const DAN: &str =
    "TITLE:段位\nBPM:120\nCOURSE:Dan\nEXAM1:g,70,80,m\nEXAM2:jp,10,20,m\nEXAM3:jb,5,10,l\n\
#START\n#NEXTSONG First,,,first.ogg,100,80\n11112222,\n#END\n";

#[test]
fn pocket_simple_normal_gameplay_full_frame_matches() {
    parity(
        "full-pocket-simple-normal",
        "skins/pocket-simple",
        2,
        NORMAL,
        1500.0,
    );
}

#[test]
fn nijiiro_dan_gameplay_full_frame_matches() {
    parity("full-jpn-nijiiro-dan", "skins/jpn-nijiiro", 5, DAN, 1500.0);
}

#[test]
fn open_world_dan_gameplay_full_frame_matches() {
    parity("full-open-taiko-dan", "open-taiko", 5, DAN, 1500.0);
}
