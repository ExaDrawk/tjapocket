use std::hint::black_box;
use std::time::{Duration, Instant};

use tja_render::{Frame, Texture};

const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;
const SAMPLE_COUNT: usize = 25;
const WARMUP_SAMPLES: usize = 3;
const FRAMES_PER_SAMPLE: usize = 3;
const LANE_HEIGHT: usize = 560;
const NOTE_SIDE: usize = 195;
const BACKGROUND: u32 = 0xFF201818;

const BAR_XS: &[f32] = &[
    28.0, 148.0, 268.0, 388.0, 508.0, 628.0, 748.0, 868.0, 988.0, 1108.0, 1228.0, 1348.0, 1468.0,
    1588.0, 1708.0, 1828.0,
];

const NOTES: &[(f32, f32, f32, u32)] = &[
    (523.0, 287.0, 97.5, 0xFFE63C28),
    (643.0, 287.0, 97.5, 0xFF2FA8DC),
    (763.0, 287.0, 97.5, 0xFFE63C28),
    (883.0, 287.0, 97.5, 0xFF2FA8DC),
    (1003.0, 287.0, 97.5, 0xFFE63C28),
    (1123.0, 287.0, 97.5, 0xFF2FA8DC),
    (1243.0, 287.0, 97.5, 0xFFE63C28),
    (1363.0, 287.0, 97.5, 0xFF2FA8DC),
    (1483.0, 287.0, 97.5, 0xFFE63C28),
    (1603.0, 287.0, 97.5, 0xFF2FA8DC),
    (1723.0, 287.0, 97.5, 0xFFE63C28),
    (1843.0, 287.0, 97.5, 0xFF2FA8DC),
    (583.0, 287.0, 97.5, 0xFFE63C28),
    (703.0, 287.0, 97.5, 0xFF2FA8DC),
    (823.0, 287.0, 97.5, 0xFFE63C28),
    (943.0, 287.0, 97.5, 0xFF2FA8DC),
    (1063.0, 287.0, 97.5, 0xFFE63C28),
    (1183.0, 287.0, 97.5, 0xFF2FA8DC),
    (1303.0, 287.0, 97.5, 0xFFE63C28),
    (1423.0, 287.0, 97.5, 0xFF2FA8DC),
    (1543.0, 287.0, 97.5, 0xFFE63C28),
    (1663.0, 287.0, 97.5, 0xFF2FA8DC),
    (1783.0, 287.0, 97.5, 0xFFE63C28),
    (1903.0, 287.0, 97.5, 0xFF2FA8DC),
    (613.0, 287.0, 97.5, 0xFFE63C28),
    (733.0, 287.0, 97.5, 0xFF2FA8DC),
    (853.0, 287.0, 97.5, 0xFFE63C28),
    (973.0, 287.0, 97.5, 0xFF2FA8DC),
    (1093.0, 287.0, 97.5, 0xFFE63C28),
    (1213.0, 287.0, 97.5, 0xFF2FA8DC),
    (1333.0, 287.0, 97.5, 0xFFE63C28),
    (1453.0, 287.0, 97.5, 0xFF2FA8DC),
];

fn reference_fill_rect(frame: &mut Frame, x: f32, y: f32, w: f32, h: f32, color: u32) {
    let x0 = x.max(0.0) as i32;
    let y0 = y.max(0.0) as i32;
    let x1 = ((x + w).min(frame.width as f32)) as i32;
    let y1 = ((y + h).min(frame.height as f32)) as i32;
    for yy in y0..y1 {
        for xx in x0..x1 {
            frame.set(xx, yy, color);
        }
    }
}

fn reference_fill_circle(frame: &mut Frame, cx: f32, cy: f32, radius: f32, color: u32) {
    if radius <= 0.0 {
        return;
    }
    let y0 = (cy - radius).floor().max(0.0) as i32;
    let y1 = ((cy + radius).ceil() as i32).min(frame.height as i32 - 1);
    let alpha = ((color >> 24) & 0xFF) as f32 / 255.0;
    let red = (color >> 16) & 0xFF;
    let green = (color >> 8) & 0xFF;
    let blue = color & 0xFF;
    for yy in y0..=y1 {
        let dy = yy as f32 - cy;
        let half_width = (radius * radius - dy * dy).sqrt();
        if !half_width.is_finite() || half_width < 0.0 {
            continue;
        }
        let x0 = (cx - half_width).ceil().max(0.0) as i32;
        let x1 = ((cx + half_width).floor() as i32).min(frame.width as i32 - 1);
        for xx in x0..=x1 {
            let index = yy as usize * frame.width + xx as usize;
            frame.pixels[index] = reference_blend(frame.pixels[index], red, green, blue, alpha);
        }
    }
}

fn reference_blend(dst: u32, red: u32, green: u32, blue: u32, alpha: f32) -> u32 {
    let dst_red = (dst >> 16) & 0xFF;
    let dst_green = (dst >> 8) & 0xFF;
    let dst_blue = dst & 0xFF;
    let red = (dst_red as f32 * (1.0 - alpha) + red as f32 * alpha) as u32;
    let green = (dst_green as f32 * (1.0 - alpha) + green as f32 * alpha) as u32;
    let blue = (dst_blue as f32 * (1.0 - alpha) + blue as f32 * alpha) as u32;
    0xFF00_0000 | (red.min(255) << 16) | (green.min(255) << 8) | blue.min(255)
}

fn draw_reference(frame: &mut Frame) {
    frame.fill(BACKGROUND);
    reference_fill_rect(frame, 0.0, 167.0, WIDTH as f32, 240.0, 0xFF101010);
    for &x in BAR_XS {
        reference_fill_rect(frame, x, 167.0, 3.0, 240.0, 0xFF9C9C9C);
    }
    for &(x, y, radius, color) in NOTES {
        reference_fill_circle(frame, x, y, radius, color);
    }
    reference_fill_circle(frame, 619.5, 384.0, 89.5, 0xFF727272);
    reference_fill_circle(frame, 619.5, 384.0, 81.5, 0xFF101010);
    reference_fill_circle(frame, 619.5, 384.0, 64.5, 0xFF9A9A9A);
    reference_fill_circle(frame, 619.5, 384.0, 57.5, 0xFF101010);
    reference_fill_circle(frame, 960.0, 1030.0, 434.5, 0xFF222222);
    reference_fill_circle(frame, 960.0, 1030.0, 420.5, 0xFFFFFFFF);
    reference_fill_circle(frame, 960.0, 900.0, 24.0, 0x8011AAEE);
}

fn draw_current(frame: &mut Frame) {
    frame.fill(BACKGROUND);
    frame.fill_rect(0.0, 167.0, WIDTH as f32, 240.0, 0xFF101010);
    for &x in BAR_XS {
        frame.fill_rect(x, 167.0, 3.0, 240.0, 0xFF9C9C9C);
    }
    for &(x, y, radius, color) in NOTES {
        frame.fill_circle(x, y, radius, color);
    }
    frame.fill_circle(619.5, 384.0, 89.5, 0xFF727272);
    frame.fill_circle(619.5, 384.0, 81.5, 0xFF101010);
    frame.fill_circle(619.5, 384.0, 64.5, 0xFF9A9A9A);
    frame.fill_circle(619.5, 384.0, 57.5, 0xFF101010);
    frame.fill_circle(960.0, 1030.0, 434.5, 0xFF222222);
    frame.fill_circle(960.0, 1030.0, 420.5, 0xFFFFFFFF);
    frame.fill_circle(960.0, 900.0, 24.0, 0x8011AAEE);
}

fn checksum(pixels: &[u32]) -> u64 {
    pixels
        .iter()
        .enumerate()
        .fold(0_u64, |hash, (index, &pixel)| {
            hash.wrapping_add((pixel as u64).wrapping_mul((index as u64) + 1))
        })
}

fn run_reference(pixels: &mut [u32], frames: usize) {
    for _ in 0..frames {
        {
            let mut frame = Frame::new(pixels, WIDTH, HEIGHT);
            draw_reference(&mut frame);
        }
        black_box(&*pixels);
    }
}

fn run_current(pixels: &mut [u32], frames: usize) {
    for _ in 0..frames {
        {
            let mut frame = Frame::new(pixels, WIDTH, HEIGHT);
            draw_current(&mut frame);
        }
        black_box(&*pixels);
    }
}

fn note_texture() -> Texture {
    let mut pixels = Vec::with_capacity(NOTE_SIDE * NOTE_SIDE);
    let center = (NOTE_SIDE as f32 - 1.0) / 2.0;
    for y in 0..NOTE_SIDE {
        for x in 0..NOTE_SIDE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let distance_squared = dx * dx + dy * dy;
            let alpha = if distance_squared <= 76.0 * 76.0 {
                0xFF
            } else if distance_squared <= 80.0 * 80.0 {
                0x80
            } else {
                0
            };
            let color = if (x / 12 + y / 12) % 2 == 0 {
                0x00E6_3C28
            } else {
                0x002F_A8DC
            };
            pixels.push(((alpha as u32) << 24) | color);
        }
    }
    Texture::from_argb(NOTE_SIDE, NOTE_SIDE, pixels)
}

fn reference_sprite_blit(frame: &mut Frame, texture: &Texture, dx: f32, dy: f32) {
    let x0 = dx.max(0.0);
    let y0 = dy.max(0.0);
    let x1 = (dx + NOTE_SIDE as f32).min(frame.width as f32);
    let y1 = (dy + NOTE_SIDE as f32).min(frame.height as f32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let x_start = x0 as usize;
    let y_start = y0 as usize;
    let x_count = (x1 - x0).ceil() as usize;
    let y_count = (y1 - y0).ceil() as usize;
    let source_x_start = (x0 - dx).max(0.0) as usize;
    let source_y_start = (y0 - dy).max(0.0) as usize;
    for row in 0..y_count {
        let source_start = (source_y_start + row) * NOTE_SIDE + source_x_start;
        let target_start = (y_start + row) * frame.width + x_start;
        for column in 0..x_count {
            let color = texture.pixels[source_start + column];
            let alpha = color >> 24;
            if alpha == 0 {
                continue;
            }
            let target = &mut frame.pixels[target_start + column];
            if alpha == 0xFF {
                *target = color;
            } else {
                *target = reference_blend(
                    *target,
                    (color >> 16) & 0xFF,
                    (color >> 8) & 0xFF,
                    color & 0xFF,
                    alpha as f32 / 255.0,
                );
            }
        }
    }
}

fn run_reference_sprites(pixels: &mut [u32], texture: &Texture, frames: usize) {
    for _ in 0..frames {
        let mut frame = Frame::new(pixels, WIDTH, LANE_HEIGHT);
        frame.fill(0);
        for &(x, y, radius, _) in NOTES {
            reference_sprite_blit(&mut frame, texture, x - radius, y - radius);
        }
        black_box(&*pixels);
    }
}

fn run_current_sprites(pixels: &mut [u32], texture: &Texture, frames: usize) {
    for _ in 0..frames {
        let mut frame = Frame::new(pixels, WIDTH, LANE_HEIGHT);
        frame.fill(0);
        for &(x, y, radius, _) in NOTES {
            texture.blit(
                &mut frame,
                0,
                0,
                NOTE_SIDE,
                NOTE_SIDE,
                x - radius,
                y - radius,
                NOTE_SIDE as f32,
                NOTE_SIDE as f32,
            );
        }
        black_box(&*pixels);
    }
}

fn measure(run: fn(&mut [u32], usize), pixels: &mut [u32]) -> Duration {
    let start = Instant::now();
    run(pixels, FRAMES_PER_SAMPLE);
    start.elapsed()
}

fn measure_sprites(
    run: fn(&mut [u32], &Texture, usize),
    pixels: &mut [u32],
    texture: &Texture,
) -> Duration {
    let start = Instant::now();
    run(pixels, texture, FRAMES_PER_SAMPLE);
    start.elapsed()
}

fn percentile(samples: &[f64], percentile: f64) -> f64 {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = ((sorted.len() as f64) * percentile).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

fn median(samples: &[f64]) -> f64 {
    percentile(samples, 0.5)
}

fn main() {
    // `cargo test --all-targets` also launches non-harness bench targets in
    // debug mode. The per-pixel reference is intentionally expensive there;
    // run this benchmark only through `cargo bench` with optimizations on.
    if cfg!(debug_assertions) {
        return;
    }

    let mut reference_pixels = vec![0_u32; WIDTH * HEIGHT];
    let mut current_pixels = vec![0_u32; WIDTH * HEIGHT];

    run_reference(&mut reference_pixels, 1);
    run_current(&mut current_pixels, 1);
    assert_eq!(
        reference_pixels, current_pixels,
        "reference and current raster output differ"
    );
    assert_eq!(checksum(&reference_pixels), checksum(&current_pixels));

    for _ in 0..WARMUP_SAMPLES {
        run_reference(&mut reference_pixels, FRAMES_PER_SAMPLE);
        run_current(&mut current_pixels, FRAMES_PER_SAMPLE);
    }

    let mut reference_us = Vec::with_capacity(SAMPLE_COUNT);
    let mut current_us = Vec::with_capacity(SAMPLE_COUNT);
    for sample in 0..SAMPLE_COUNT {
        let (reference_elapsed, current_elapsed) = if sample % 2 == 0 {
            let reference_elapsed = measure(run_reference, &mut reference_pixels);
            let current_elapsed = measure(run_current, &mut current_pixels);
            (reference_elapsed, current_elapsed)
        } else {
            let current_elapsed = measure(run_current, &mut current_pixels);
            let reference_elapsed = measure(run_reference, &mut reference_pixels);
            (reference_elapsed, current_elapsed)
        };
        reference_us.push(reference_elapsed.as_secs_f64() * 1_000_000.0 / FRAMES_PER_SAMPLE as f64);
        current_us.push(current_elapsed.as_secs_f64() * 1_000_000.0 / FRAMES_PER_SAMPLE as f64);
        assert_eq!(checksum(&reference_pixels), checksum(&current_pixels));
    }

    let reference_median = median(&reference_us);
    let current_median = median(&current_us);
    println!(
        "raster_primitives: {WIDTH}x{HEIGHT}, {SAMPLE_COUNT} samples x {FRAMES_PER_SAMPLE} frames"
    );
    println!(
        "reference: median={:.2} us/frame p95={:.2} us/frame",
        reference_median,
        percentile(&reference_us, 0.95)
    );
    println!(
        "current:   median={:.2} us/frame p95={:.2} us/frame",
        current_median,
        percentile(&current_us, 0.95)
    );
    println!("median speedup: {:.2}x", reference_median / current_median);

    let texture = note_texture();
    let mut reference_sprite_pixels = vec![0_u32; WIDTH * LANE_HEIGHT];
    let mut current_sprite_pixels = vec![0_u32; WIDTH * LANE_HEIGHT];
    run_reference_sprites(&mut reference_sprite_pixels, &texture, 1);
    run_current_sprites(&mut current_sprite_pixels, &texture, 1);
    assert_eq!(reference_sprite_pixels, current_sprite_pixels);
    for _ in 0..WARMUP_SAMPLES {
        run_reference_sprites(&mut reference_sprite_pixels, &texture, FRAMES_PER_SAMPLE);
        run_current_sprites(&mut current_sprite_pixels, &texture, FRAMES_PER_SAMPLE);
    }
    let mut reference_sprite_us = Vec::with_capacity(SAMPLE_COUNT);
    let mut current_sprite_us = Vec::with_capacity(SAMPLE_COUNT);
    for sample in 0..SAMPLE_COUNT {
        let (reference_elapsed, current_elapsed) = if sample % 2 == 0 {
            let reference_elapsed = measure_sprites(
                run_reference_sprites,
                &mut reference_sprite_pixels,
                &texture,
            );
            let current_elapsed =
                measure_sprites(run_current_sprites, &mut current_sprite_pixels, &texture);
            (reference_elapsed, current_elapsed)
        } else {
            let current_elapsed =
                measure_sprites(run_current_sprites, &mut current_sprite_pixels, &texture);
            let reference_elapsed = measure_sprites(
                run_reference_sprites,
                &mut reference_sprite_pixels,
                &texture,
            );
            (reference_elapsed, current_elapsed)
        };
        reference_sprite_us
            .push(reference_elapsed.as_secs_f64() * 1_000_000.0 / FRAMES_PER_SAMPLE as f64);
        current_sprite_us
            .push(current_elapsed.as_secs_f64() * 1_000_000.0 / FRAMES_PER_SAMPLE as f64);
        assert_eq!(
            checksum(&reference_sprite_pixels),
            checksum(&current_sprite_pixels)
        );
    }
    let reference_sprite_median = median(&reference_sprite_us);
    let current_sprite_median = median(&current_sprite_us);
    println!(
        "transparent note sprites: {WIDTH}x{LANE_HEIGHT}, {} sprites/frame",
        NOTES.len()
    );
    println!(
        "reference: median={:.2} us/frame p95={:.2} us/frame",
        reference_sprite_median,
        percentile(&reference_sprite_us, 0.95)
    );
    println!(
        "current:   median={:.2} us/frame p95={:.2} us/frame",
        current_sprite_median,
        percentile(&current_sprite_us, 0.95)
    );
    println!(
        "sprite median speedup: {:.2}x",
        reference_sprite_median / current_sprite_median
    );
}
