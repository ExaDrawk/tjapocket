//! CPU rasterizer vs GPU replay parity for the recorded primitives.

use tja_render::gpu::GpuFrameRecorder;
use tja_render::{BlendMode, Frame, Texture};
use tja_render_gpu::GpuRenderer;

fn channels(pixel: u32) -> [i32; 4] {
    [
        (pixel >> 24) as i32,
        ((pixel >> 16) & 255) as i32,
        ((pixel >> 8) & 255) as i32,
        (pixel & 255) as i32,
    ]
}

/// Returns (pixels over tolerance, max channel delta, alpha-mask mismatch).
fn compare(cpu: &[u32], gpu: &[u32], tolerance: i32) -> (usize, i32, usize) {
    let mut over = 0;
    let mut max = 0;
    let mut mask = 0;
    let mut shown = 0;
    for (index, (a, b)) in cpu.iter().zip(gpu).enumerate() {
        let ca = channels(*a);
        let cb = channels(*b);
        let delta = ca.iter().zip(cb).map(|(x, y)| (x - y).abs()).max().unwrap();
        max = max.max(delta);
        if delta > tolerance {
            over += 1;
            if shown < 12 {
                shown += 1;
                eprintln!(
                    "  diff at ({}, {}): cpu={:08x} gpu={:08x}",
                    index % 63,
                    index / 63,
                    a,
                    b
                );
            }
        }
        if (ca[0] == 0) != (cb[0] == 0) {
            mask += 1;
        }
    }
    (over, max, mask)
}

fn gradient_texture() -> Texture {
    let (w, h) = (7usize, 5usize);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let a = ((x * 37 + y * 11) % 256) as u32;
            pixels.push((a << 24) | ((x * 36) as u32) << 16 | ((y * 51) as u32) << 8 | 90);
        }
    }
    Texture::from_argb(w, h, pixels)
}

#[test]
fn single_rect_matches() {
    let Some(mut renderer) = GpuRenderer::new() else {
        return;
    };
    let (w, h) = (16usize, 16usize);
    let mut cpu_pixels = vec![0u32; w * h];
    let mut recorder = GpuFrameRecorder::new(w, h);
    {
        let mut cpu = Frame::new(&mut cpu_pixels, w, h);
        let mut gpu = Frame::new_gpu(&mut recorder, 0.0, 0.0);
        for frame in [&mut cpu, &mut gpu] {
            frame.fill_rect(2.0, 3.0, 5.0, 4.0, 0xFFFF0000);
        }
    }
    let gpu_pixels = renderer.render(&recorder);
    eprintln!(
        "single rect cpu {:08x} gpu {:08x}",
        cpu_pixels[4 * w + 3],
        gpu_pixels[4 * w + 3]
    );
    let (over, max, mask) = compare(&cpu_pixels, &gpu_pixels, 2);
    eprintln!("single: over={over} max={max} mask={mask}");
    assert_eq!(mask, 0);
    assert!(over < 4);
}

#[test]
fn primitives_match_the_cpu_rasterizer() {
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let (w, h) = (63usize, 47usize);
    let mut cpu_pixels = vec![0u32; w * h];
    let mut recorder = GpuFrameRecorder::new(w, h);
    {
        let mut cpu = Frame::new(&mut cpu_pixels, w, h);
        let mut gpu = Frame::new_gpu(&mut recorder, 0.0, 0.0);
        for frame in [&mut cpu, &mut gpu] {
            frame.fill(0xFF20_3040);
            frame.fill_rect(3.0, 5.0, 20.0, 9.0, 0x80FF_4000);
            frame.fill_circle(40.0, 20.0, 12.0, 0xCC00_80FF);
            frame.set(1, 1, 0xFFFF_FFFF);
            frame.with_clip(10.0, 10.0, 30.0, 25.0, |frame| {
                frame.fill_rect(0.0, 0.0, 50.0, 50.0, 0x4000_FF00);
            });
        }
    }
    let gpu_pixels = renderer.render(&recorder);
    eprintln!(
        "probe rect {:08x}/{:08x} circle {:08x}/{:08x} set {:08x}/{:08x}",
        cpu_pixels[10 * w + 10],
        gpu_pixels[10 * w + 10],
        cpu_pixels[20 * w + 40],
        gpu_pixels[20 * w + 40],
        cpu_pixels[w + 1],
        gpu_pixels[w + 1],
    );
    let (over, max, mask) = compare(&cpu_pixels, &gpu_pixels, 2);
    eprintln!("primitives: over={over} max={max} mask={mask}");
    assert_eq!(mask, 0, "structural alpha mismatch");
    assert!(over * 200 < w * h, "too many pixels over tolerance: {over}");
}

#[test]
fn sprites_match_the_cpu_rasterizer() {
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let texture = gradient_texture();
    let (w, h) = (80usize, 60usize);
    let mut cpu_pixels = vec![0u32; w * h];
    let mut recorder = GpuFrameRecorder::new(w, h);
    {
        let mut cpu = Frame::new(&mut cpu_pixels, w, h);
        let mut gpu = Frame::new_gpu(&mut recorder, 0.0, 0.0);
        for frame in [&mut cpu, &mut gpu] {
            frame.fill(0xFF10_1010);
            texture.blit(frame, 0, 0, 7, 5, 2.0, 3.0, 14.0, 10.0);
            texture.blit_with_opacity_tint_blend(
                frame,
                0,
                0,
                7,
                5,
                20.0,
                3.0,
                14.0,
                10.0,
                0.7,
                Some(0xFFFF_8000),
                BlendMode::Normal,
            );
            texture.blit_rotated_with_opacity_tint_blend(
                frame,
                0,
                0,
                7,
                5,
                45.0,
                25.0,
                20.0,
                14.0,
                23.0,
                0.8,
                Some(0xFF00_FFFF),
                BlendMode::Normal,
            );
            texture.blit_linear(frame, 0, 0, 7, 5, 10.0, 35.0, 25.0, 16.0);
            texture.blit_rotated_linear(
                frame,
                0,
                0,
                7,
                5,
                60.0,
                40.0,
                18.0,
                12.0,
                -15.0,
                0.9,
                None,
                BlendMode::Add,
            );
        }
    }
    let gpu_pixels = renderer.render(&recorder);
    let (over, max, mask) = compare(&cpu_pixels, &gpu_pixels, 8);
    eprintln!("sprites: over={over} max={max} mask={mask}");
    assert!(mask * 1000 < w * h, "structural alpha mismatch: {mask}");
    assert!(over * 20 < w * h, "too many pixels over tolerance: {over}");
}
