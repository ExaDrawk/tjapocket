use super::*;
use tja_render::gpu::GpuCommand;

fn read_texture(
    renderer: &GpuRenderer,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Vec<u32> {
    let bytes_per_row = align_row(width * 4);
    let buffer = renderer.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("test readback"),
        size: (bytes_per_row * height) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = renderer
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    renderer.queue.submit(Some(encoder.finish()));
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    renderer
        .device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .unwrap();
    let data = slice.get_mapped_range().unwrap();
    let mut pixels = vec![0u32; (width * height) as usize];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let at = y * bytes_per_row as usize + x * 4;
            pixels[y * width as usize + x] = ((data[at + 3] as u32) << 24)
                | ((data[at] as u32) << 16)
                | ((data[at + 1] as u32) << 8)
                | data[at + 2] as u32;
        }
    }
    drop(data);
    buffer.unmap();
    pixels
}

#[test]
fn the_fit_is_the_cpu_blit_fit() {
    // Same formulas as `LuaDanScreen::blit_logical` (tja-app).
    for (target, expected) in [
        (
            (2400u32, 1080u32),
            PresentFit {
                scale: 1.0,
                left: 240,
                top: 0,
                width: 1920,
                height: 1080,
            },
        ),
        (
            (1920, 1080),
            PresentFit {
                scale: 1.0,
                left: 0,
                top: 0,
                width: 1920,
                height: 1080,
            },
        ),
        (
            (960, 540),
            PresentFit {
                scale: 0.5,
                left: 0,
                top: 0,
                width: 960,
                height: 540,
            },
        ),
        (
            (1000, 1000),
            PresentFit {
                scale: 1000.0 / 1920.0,
                left: 0,
                top: 218,
                width: 1000,
                height: 563,
            },
        ),
    ] {
        assert_eq!(
            present_fit((1920, 1080), target),
            expected,
            "target {target:?}"
        );
    }
}

/// The texture cache is bounded by its budget, evicts least recently used
/// first, and never evicts a texture the current frame is drawing.
#[test]
fn the_texture_cache_evicts_least_recently_used_up_to_its_budget() {
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let textures: Vec<Texture> = (0..10u32)
        .map(|index| Texture::from_argb(64, 64, vec![0xFF00_0000 | index; 64 * 64]))
        .collect();
    let each = 64 * 64 * 4;
    // Room for three textures plus the 4 pinned bytes of the white texture.
    renderer.set_texture_budget(each * 3 + 4);

    // Frame 1 draws all ten: the working set is over budget, and none of
    // the frame's own textures may be dropped.
    let frame_first = renderer.texture_tick;
    for texture in &textures {
        renderer.texture_entry(texture);
    }
    renderer.trim_texture_cache(frame_first);
    assert_eq!(
        renderer.texture_cache_stats().0,
        11,
        "white plus ten used in this frame"
    );

    // Frame 2 draws only the first texture: the other nine age out, oldest
    // first, until the budget is met.
    let frame_first = renderer.texture_tick;
    renderer.texture_entry(&textures[0]);
    renderer.trim_texture_cache(frame_first);
    let (count, bytes) = renderer.texture_cache_stats();
    assert_eq!(
        count, 4,
        "white, the used one, and the two newest of the old frame"
    );
    assert!(
        bytes <= renderer.texture_budget,
        "bytes {bytes} over budget"
    );
    assert!(bytes < 11 * each, "evicted something");
}

#[test]
fn present_matches_the_cpu_blit() {
    let Some(mut renderer) = GpuRenderer::new() else {
        eprintln!("no wgpu adapter; skipping");
        return;
    };
    let mut recorder = GpuFrameRecorder::new(64, 36);
    recorder.push(GpuCommand::Fill { color: 0xFF20_4060 }, None);
    recorder.push(
        GpuCommand::SolidRect {
            x: 5,
            y: 4,
            w: 20,
            h: 10,
            color: 0xFFFF_0000,
            opacity: 1.0,
        },
        None,
    );
    recorder.push(
        GpuCommand::Set {
            x: 63,
            y: 35,
            color: 0xFF00_FF00,
            opacity: 1.0,
        },
        None,
    );
    let source_index = renderer.compose(&recorder);
    let source = renderer.read_back(source_index);
    let (target_w, target_h) = (100u32, 50u32);
    let target = renderer.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("present test target"),
        size: wgpu::Extent3d {
            width: target_w,
            height: target_h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.draw_present(
        &view,
        wgpu::TextureFormat::Rgba8Unorm,
        (target_w, target_h),
        source_index,
    );
    let gpu = read_texture(&renderer, &target, target_w, target_h);

    let fit = present_fit((64, 36), (target_w, target_h));
    let mut expected = vec![0xFF00_0000u32; (target_w * target_h) as usize];
    for y in 0..fit.height {
        for x in 0..fit.width {
            let sx = (((x as f32 + 0.5) / fit.scale) as usize).min(63);
            let sy = (((y as f32 + 0.5) / fit.scale) as usize).min(35);
            let texel = source[sy * 64 + sx];
            expected[((fit.top + y) * target_w + fit.left + x) as usize] =
                (texel & 0x00FF_FFFF) | 0xFF00_0000;
        }
    }
    let mut wrong = 0;
    for (index, (a, b)) in gpu.iter().zip(&expected).enumerate() {
        if a != b {
            if wrong < 8 {
                eprintln!(
                    "at ({}, {}): gpu={a:08x} cpu={b:08x}",
                    index % target_w as usize,
                    index / target_w as usize
                );
            }
            wrong += 1;
        }
    }
    assert_eq!(wrong, 0, "{wrong} pixels differ from the CPU blit");
}
