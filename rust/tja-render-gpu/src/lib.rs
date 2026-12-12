//! wgpu replay of the GPU draw list recorded by `tja-render`.
//!
//! The CPU rasterizer in `tja-render` is the reference: this crate renders the
//! same command list on the GPU (offscreen, headless) and reads the pixels
//! back. Blend modes that need the destination colour (multiply, screen) are
//! rendered with a ping-pong target; normal/add/subtract use fixed-function
//! blending.

use std::borrow::Cow;
use std::collections::HashMap;

use tja_render::gpu::{GpuCommand, GpuDraw, GpuFrameRecorder};
use tja_render::{BlendMode, Texture};
use wgpu::util::DeviceExt;
mod shader;

use shader::{PRESENT_SHADER, SHADER};
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    src_rect: [f32; 4],
    color: [f32; 4],
    clip: [f32; 4],
    dst_center: [f32; 2],
    dst_size: [f32; 2],
    tex_size: [f32; 2],
    rotation: f32,
    flags: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum PipelineKind {
    Normal,
    Add,
    Sub,
    Replace,
    Read,
}

struct TextureEntry {
    _texture: wgpu::Texture,
    bind_groups: [wgpu::BindGroup; 2],
    /// RGBA8 bytes of the GPU texture, for the memory report.
    bytes: usize,
    /// The cache tick of the last frame that drew this texture. The cache evicts
    /// the smallest tick first (least recently used).
    last_used: u64,
}

/// Byte budget of the GPU texture cache until the Android side sets one
/// (`set_gpu_texture_budget`, from SkinCachePolicy). A busy 720p gameplay frame
/// holds 12-22 MB of GPU textures; a 1080p frame is about 2.25x the pixels, so 64 MB
/// covers the busiest measured screen with headroom while bounding a long session.
pub const DEFAULT_GPU_TEXTURE_BUDGET: usize = 64 * 1024 * 1024;

static GPU_TEXTURE_BUDGET: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(DEFAULT_GPU_TEXTURE_BUDGET);

/// Sets the byte budget of the GPU texture cache. The Android skin cache policy
/// gives this cache a share of the same device budget as the CPU skin cache and
/// the bitmap cache, so the GPU does not hold a second unbounded copy.
pub fn set_gpu_texture_budget(bytes: usize) {
    GPU_TEXTURE_BUDGET.store(bytes.max(1), std::sync::atomic::Ordering::Relaxed);
}

pub fn gpu_texture_budget() -> usize {
    GPU_TEXTURE_BUDGET.load(std::sync::atomic::Ordering::Relaxed)
}

/// GPU texture bytes currently alive, for the memory report.
static GPU_TEXTURE_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static GPU_TEXTURE_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn gpu_texture_stats() -> (usize, usize) {
    use std::sync::atomic::Ordering;
    (
        GPU_TEXTURE_COUNT.load(Ordering::Relaxed),
        GPU_TEXTURE_BYTES.load(Ordering::Relaxed),
    )
}

impl Drop for TextureEntry {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering;
        GPU_TEXTURE_COUNT.fetch_sub(1, Ordering::Relaxed);
        GPU_TEXTURE_BYTES.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

enum Action {
    Fill([f64; 4]),
    Draw {
        kind: PipelineKind,
        bind: usize,
        filter: u8,
        first: u32,
        count: u32,
        read_multiply: bool,
    },
}

pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    width: u32,
    height: u32,
    uniform: wgpu::Buffer,
    uniform_bind_group_layout: wgpu::BindGroupLayout,
    pipelines: HashMap<PipelineKind, wgpu::RenderPipeline>,
    read_multiply_pipeline: wgpu::RenderPipeline,
    read_screen_pipeline: wgpu::RenderPipeline,
    read_bind_group_layout: wgpu::BindGroupLayout,
    sampler_nearest: wgpu::Sampler,
    sampler_linear: wgpu::Sampler,
    white: usize,
    textures: HashMap<usize, TextureEntry>,
    /// Monotonic clock for the texture cache's least-recently-used order.
    texture_tick: u64,
    /// Byte budget of the texture cache (see [`set_gpu_texture_budget`]).
    texture_budget: usize,
    targets: Vec<wgpu::Texture>,
    target_views: Vec<wgpu::TextureView>,
    read_bind_groups: Vec<wgpu::BindGroup>,
    readback: Option<wgpu::Buffer>,
    /// Fits the composed logical frame onto a window surface (the Lua screens).
    present: PresentPass,
    /// Stretches the composed frame to the surface instead of letterboxing it
    /// (the gameplay screen's STRETCH aspect mode).
    present_stretch: bool,
    /// The window surface, when one is attached.
    surface: Option<SurfaceState>,
}

/// The letterbox fit of the logical frame on a target, computed exactly as the
/// CPU blit (`LuaDanScreen::blit_logical`) does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PresentFit {
    pub scale: f32,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

/// Aspect-fits a `source` frame into `target`, centred.
pub fn present_fit(source: (u32, u32), target: (u32, u32)) -> PresentFit {
    let scale = (target.0 as f32 / source.0 as f32).min(target.1 as f32 / source.1 as f32);
    let width = ((source.0 as f32 * scale).round() as u32).min(target.0);
    let height = ((source.1 as f32 * scale).round() as u32).min(target.1);
    PresentFit {
        scale,
        left: (target.0 - width) / 2,
        top: (target.1 - height) / 2,
        width,
        height,
    }
}

/// The pipeline that draws the composed frame onto a window surface.
struct PresentPass {
    /// Created on first use for the target's format.
    pipeline: Option<wgpu::RenderPipeline>,
    format: Option<wgpu::TextureFormat>,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform: wgpu::Buffer,
}

/// An attached window surface and its configuration.
struct SurfaceState {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// Kept alive while the surface exists.
    _instance: wgpu::Instance,
}

fn align_row(bytes: u32) -> u32 {
    (bytes + 255) & !255
}

impl GpuRenderer {
    /// Create a headless renderer. Returns None when no adapter is available.
    pub fn new() -> Option<GpuRenderer> {
        let instance = new_instance();
        let adapter = request_adapter(&instance, None)?;
        Self::with_adapter(instance, adapter, None).ok()
    }

    /// Create a renderer that presents to a native window (`ANativeWindow` on
    /// Android). The error says at which step it failed.
    ///
    /// # Safety
    /// `window` must be a valid native window handle for this platform and
    /// outlive the returned renderer.
    pub unsafe fn new_for_window(
        window: *mut core::ffi::c_void,
        width: u32,
        height: u32,
    ) -> Result<GpuRenderer, String> {
        let instance = new_instance();
        let non_null = std::ptr::NonNull::new(window).ok_or("the window is null")?;
        let handle =
            raw_window_android(non_null).ok_or("no Android window handle on this platform")?;
        let surface = unsafe {
            instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: raw_display_android(),
                raw_window_handle: handle,
            })
        }
        .map_err(|error| format!("create_surface: {error}"))?;
        let adapter = request_adapter(&instance, Some(&surface))
            .ok_or("no adapter compatible with the surface")?;
        Self::with_adapter(instance, adapter, Some((surface, width, height)))
    }

    fn with_adapter(
        instance: wgpu::Instance,
        adapter: wgpu::Adapter,
        surface: Option<(wgpu::Surface<'static>, u32, u32)>,
    ) -> Result<GpuRenderer, String> {
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("tja-render-gpu"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|error| format!("request_device on {}: {error}", info.backend))?;
        device.on_uncaptured_error(std::sync::Arc::new(|error| {
            panic!("wgpu error: {error}");
        }));

        let surface = match surface {
            Some((surface, width, height)) => {
                let capabilities = surface.get_capabilities(&adapter);
                if capabilities.formats.is_empty() {
                    return Err(format!("the surface has no format on {}", info.backend));
                }
                let format = capabilities
                    .formats
                    .iter()
                    .copied()
                    .find(|format| !format!("{format:?}").contains("Srgb"))
                    .unwrap_or(capabilities.formats[0]);
                let present_mode = if capabilities
                    .present_modes
                    .contains(&wgpu::PresentMode::Fifo)
                {
                    wgpu::PresentMode::Fifo
                } else {
                    capabilities.present_modes[0]
                };
                let alpha_mode = capabilities
                    .alpha_modes
                    .iter()
                    .copied()
                    .find(|mode| *mode == wgpu::CompositeAlphaMode::Opaque)
                    .unwrap_or(capabilities.alpha_modes[0]);
                let config = wgpu::SurfaceConfiguration {
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    format,
                    color_space: wgpu::SurfaceColorSpace::Auto,
                    width: width.max(1),
                    height: height.max(1),
                    present_mode,
                    alpha_mode,
                    view_formats: vec![],
                    desired_maximum_frame_latency: 1,
                };
                surface.configure(&device, &config);
                Some(SurfaceState {
                    surface,
                    config,
                    _instance: instance,
                })
            }
            None => None,
        };

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("tja-render-gpu shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(SHADER)),
        });

        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("source layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let read_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("destination layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });

        let instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Instance>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x4,
                1 => Float32x4,
                2 => Float32x4,
                3 => Float32x2,
                4 => Float32x2,
                5 => Float32x2,
                6 => Float32,
                7 => Uint32
            ],
        };

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("source pipeline layout"),
            bind_group_layouts: &[Some(&uniform_bind_group_layout)],
            immediate_size: 0,
        });
        let read_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("read pipeline layout"),
            bind_group_layouts: &[
                Some(&uniform_bind_group_layout),
                Some(&read_bind_group_layout),
            ],
            immediate_size: 0,
        });

        let make_pipeline = |label: &str,
                             layout: &wgpu::PipelineLayout,
                             blend: Option<wgpu::BlendState>,
                             entry: &str| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(instance_layout.clone())],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let normal_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let add_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let sub_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::ReverseSubtract,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let replace_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::Zero,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let mut pipelines = HashMap::new();
        pipelines.insert(
            PipelineKind::Normal,
            make_pipeline("normal", &pipeline_layout, Some(normal_blend), "fs_fixed"),
        );
        pipelines.insert(
            PipelineKind::Add,
            make_pipeline("add", &pipeline_layout, Some(add_blend), "fs_fixed"),
        );
        pipelines.insert(
            PipelineKind::Sub,
            make_pipeline("sub", &pipeline_layout, Some(sub_blend), "fs_fixed"),
        );
        pipelines.insert(
            PipelineKind::Replace,
            make_pipeline("replace", &pipeline_layout, Some(replace_blend), "fs_fixed"),
        );
        let read_multiply_pipeline = make_pipeline(
            "read multiply",
            &read_pipeline_layout,
            Some(replace_blend),
            "fs_read",
        );
        let read_screen_pipeline = make_pipeline(
            "read screen",
            &read_pipeline_layout,
            Some(replace_blend),
            "fs_read",
        );

        let sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // 1x1 white texture for solid shapes.
        let white_texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("white"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &white_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[255, 255, 255, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let white_view = white_texture.create_view(&wgpu::TextureViewDescriptor::default());
        let white_nearest = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("white nearest"),
            layout: &uniform_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler_nearest),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let white_linear = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("white linear"),
            layout: &uniform_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&white_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler_linear),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        let mut textures = HashMap::new();
        GPU_TEXTURE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        GPU_TEXTURE_BYTES.fetch_add(4, std::sync::atomic::Ordering::Relaxed);
        textures.insert(
            0,
            TextureEntry {
                _texture: white_texture,
                bind_groups: [white_nearest, white_linear],
                bytes: 4,
                last_used: 0,
            },
        );

        let (target, target_view) = make_target(&device, 1, 1);
        let targets = vec![target];
        let target_views = vec![target_view];
        let read_bind_groups = vec![make_read_bind_group(
            &device,
            &read_bind_group_layout,
            &target_views[0],
        )];
        let present = make_present_pass(&device);

        Ok(GpuRenderer {
            device,
            queue,
            width: 0,
            height: 0,
            uniform,
            uniform_bind_group_layout,
            pipelines,
            read_multiply_pipeline,
            read_screen_pipeline,
            read_bind_group_layout,
            sampler_nearest,
            sampler_linear,
            white: 0,
            textures,
            texture_tick: 0,
            texture_budget: gpu_texture_budget(),
            targets,
            target_views,
            read_bind_groups,
            readback: None,
            present,
            present_stretch: false,
            surface,
        })
    }

    fn resize(&mut self, width: u32, height: u32) {
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.queue.write_buffer(
            &self.uniform,
            0,
            bytemuck::cast_slice(&[width as f32, height as f32, 0.0, 0.0]),
        );
        let count = self.targets.len();
        let mut targets = Vec::with_capacity(count);
        let mut views = Vec::with_capacity(count);
        for _ in 0..count {
            let (target, view) = make_target(&self.device, width, height);
            targets.push(target);
            views.push(view);
        }
        self.read_bind_groups = views
            .iter()
            .map(|view| make_read_bind_group(&self.device, &self.read_bind_group_layout, view))
            .collect();
        self.targets = targets;
        self.target_views = views;
        self.readback = None;
    }

    /// Creates the second composition target the first time a blend reads the
    /// destination (multiply/screen) needs it. Screens that only use
    /// normal/add/sub/replace never pay for the ping-pong pair.
    fn ensure_second_target(&mut self) {
        if self.target_views.len() > 1 {
            return;
        }
        let (target, view) = make_target(&self.device, self.width, self.height);
        let read_bind = make_read_bind_group(&self.device, &self.read_bind_group_layout, &view);
        self.targets.push(target);
        self.target_views.push(view);
        self.read_bind_groups.push(read_bind);
    }

    fn texture_entry(&mut self, texture: &Texture) -> usize {
        // Key by the storage's stable id, not its address: the CPU pixels are
        // not retained here (CTexture disposes its bitmap after the GL upload,
        // CTexture.cs:416-418), so the allocation may be freed and its address
        // reused while this GPU texture is still cached.
        let key = texture.id() as usize;
        self.texture_tick += 1;
        let tick = self.texture_tick;
        if let Some(entry) = self.textures.get_mut(&key) {
            entry.last_used = tick;
            return key;
        }
        {
            let (gpu_texture, view) = upload_texture(&self.device, &self.queue, texture);
            let make_bind = |sampler: &wgpu::Sampler| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("source bind group"),
                    layout: &self.uniform_bind_group_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: self.uniform.as_entire_binding(),
                        },
                    ],
                })
            };
            let nearest = make_bind(&self.sampler_nearest);
            let linear = make_bind(&self.sampler_linear);
            GPU_TEXTURE_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            GPU_TEXTURE_BYTES.fetch_add(
                texture.width * texture.height * 4,
                std::sync::atomic::Ordering::Relaxed,
            );
            self.textures.insert(
                key,
                TextureEntry {
                    _texture: gpu_texture,
                    bind_groups: [nearest, linear],
                    bytes: texture.width * texture.height * 4,
                    last_used: tick,
                },
            );
        }
        key
    }

    /// Evicts the least recently used textures until the cache fits its budget.
    /// Textures at a tick above `frame_first` were drawn in the frame being
    /// replayed and are never evicted: a frame's own working set is a hard
    /// minimum, so a budget below it bounds the cache between frames instead of
    /// breaking the frame that is drawing.
    fn trim_texture_cache(&mut self, frame_first: u64) {
        let bytes = |cache: &HashMap<usize, TextureEntry>| -> usize {
            cache.values().map(|entry| entry.bytes).sum()
        };
        if bytes(&self.textures) <= self.texture_budget {
            return;
        }
        let mut order: Vec<(u64, usize)> = self
            .textures
            .iter()
            .filter(|(key, entry)| **key != self.white && entry.last_used <= frame_first)
            .map(|(key, entry)| (entry.last_used, *key))
            .collect();
        order.sort_by_key(|(last_used, _)| *last_used);
        for (_, key) in order {
            if bytes(&self.textures) <= self.texture_budget {
                break;
            }
            self.textures.remove(&key);
        }
    }

    /// `(textures, bytes)` held by this renderer's GPU texture cache.
    pub fn texture_cache_stats(&self) -> (usize, usize) {
        (
            self.textures.len(),
            self.textures.values().map(|entry| entry.bytes).sum(),
        )
    }

    /// Sets this renderer's texture cache budget (default: [`gpu_texture_budget`]).
    pub fn set_texture_budget(&mut self, bytes: usize) {
        self.texture_budget = bytes.max(1);
    }

    /// Replay a recorded frame and return premultiplied ARGB pixels.
    pub fn render(&mut self, recorder: &GpuFrameRecorder) -> Vec<u32> {
        let current = self.compose(recorder);
        self.read_back(current)
    }

    /// Replay a recorded frame into the offscreen target, returning the index of
    /// the target holding the result.
    fn compose(&mut self, recorder: &GpuFrameRecorder) -> usize {
        let width = recorder.width.max(1) as u32;
        let height = recorder.height.max(1) as u32;
        self.resize(width, height);
        // Every texture drawn in this frame gets a tick above this one.
        let frame_first = self.texture_tick;

        let mut instances: Vec<Instance> = Vec::new();
        let mut actions: Vec<Action> = Vec::new();

        for GpuDraw { command, clip } in &recorder.draws {
            let clip = clip.map_or([0.0, 0.0, 0.0, 0.0], |[x0, y0, x1, y1]| {
                [x0 as f32, y0 as f32, x1 as f32, y1 as f32]
            });
            match command {
                GpuCommand::Fill { color } => {
                    let [a, r, g, b] = argb_components(*color);
                    actions.push(Action::Fill([
                        r as f64 / 255.0 * a as f64 / 255.0,
                        g as f64 / 255.0 * a as f64 / 255.0,
                        b as f64 / 255.0 * a as f64 / 255.0,
                        a as f64 / 255.0,
                    ]));
                }
                GpuCommand::SolidRect {
                    x,
                    y,
                    w,
                    h,
                    color,
                    opacity,
                } => {
                    if *w <= 0 || *h <= 0 {
                        continue;
                    }
                    let [a, r, g, b] = argb_components(*color);
                    let alpha = a as f32 / 255.0 * opacity;
                    let kind = if *opacity >= 1.0 {
                        PipelineKind::Replace
                    } else {
                        PipelineKind::Normal
                    };
                    let flags = 4u32 | if kind == PipelineKind::Replace { 8 } else { 0 };
                    push_instance(
                        &mut instances,
                        &mut actions,
                        Instance {
                            dst_center: [*x as f32 + *w as f32 / 2.0, *y as f32 + *h as f32 / 2.0],
                            dst_size: [*w as f32, *h as f32],
                            rotation: 0.0,
                            src_rect: [0.0, 0.0, 1.0, 1.0],
                            tex_size: [1.0, 1.0],
                            color: [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha],
                            clip,
                            flags,
                        },
                        kind,
                        self.white,
                        0,
                    );
                }
                GpuCommand::Set {
                    x,
                    y,
                    color,
                    opacity,
                } => {
                    let [a, r, g, b] = argb_components(*color);
                    let alpha = a as f32 / 255.0 * opacity;
                    let kind = if *opacity >= 1.0 {
                        PipelineKind::Replace
                    } else {
                        PipelineKind::Normal
                    };
                    let flags = 4u32 | if kind == PipelineKind::Replace { 8 } else { 0 };
                    push_instance(
                        &mut instances,
                        &mut actions,
                        Instance {
                            dst_center: [*x as f32 + 0.5, *y as f32 + 0.5],
                            dst_size: [1.0, 1.0],
                            rotation: 0.0,
                            src_rect: [0.0, 0.0, 1.0, 1.0],
                            tex_size: [1.0, 1.0],
                            color: [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha],
                            clip,
                            flags,
                        },
                        kind,
                        self.white,
                        0,
                    );
                }
                GpuCommand::Circle {
                    cx,
                    cy,
                    radius,
                    color,
                    opacity,
                } => {
                    if *radius <= 0.0 {
                        continue;
                    }
                    let [a, r, g, b] = argb_components(*color);
                    let alpha = a as f32 / 255.0 * opacity;
                    push_instance(
                        &mut instances,
                        &mut actions,
                        Instance {
                            dst_center: [*cx, *cy],
                            dst_size: [radius * 2.0, radius * 2.0],
                            rotation: 0.0,
                            src_rect: [0.0, 0.0, 1.0, 1.0],
                            tex_size: [1.0, 1.0],
                            color: [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, alpha],
                            clip,
                            flags: 2 | 4,
                        },
                        PipelineKind::Normal,
                        self.white,
                        0,
                    );
                }
                GpuCommand::Sprite {
                    texture,
                    src,
                    dst,
                    opacity,
                    tint,
                    blend,
                    filter,
                    text,
                } => {
                    if dst.width <= 0.0 || dst.height <= 0.0 || src[2] <= 0.0 || src[3] <= 0.0 {
                        continue;
                    }
                    let bind = self.texture_entry(texture);
                    let tint = tint.unwrap_or(0xFFFF_FFFF);
                    let [ta, tr, tg, tb] = argb_components(tint);
                    let tint_alpha = if ta == 0 { 1.0 } else { ta as f32 / 255.0 };
                    let kind = match blend {
                        BlendMode::Normal => PipelineKind::Normal,
                        BlendMode::Add => PipelineKind::Add,
                        BlendMode::Sub => PipelineKind::Sub,
                        BlendMode::Multi | BlendMode::Screen => PipelineKind::Read,
                    };
                    let flags = u32::from(dst.flip_x)
                        | if *blend == BlendMode::Multi { 16 } else { 0 }
                        | if *text { 32 } else { 0 };
                    let instance = Instance {
                        dst_center: [dst.center_x, dst.center_y],
                        dst_size: [dst.width, dst.height],
                        rotation: dst.rotation_degrees.to_radians(),
                        src_rect: *src,
                        tex_size: [texture.width as f32, texture.height as f32],
                        color: [
                            tr as f32 / 255.0,
                            tg as f32 / 255.0,
                            tb as f32 / 255.0,
                            opacity * tint_alpha,
                        ],
                        clip,
                        flags,
                    };
                    if kind == PipelineKind::Read {
                        let first = instances.len() as u32;
                        instances.push(instance);
                        actions.push(Action::Draw {
                            kind,
                            bind,
                            filter: *filter as u8,
                            first,
                            count: 1,
                            read_multiply: *blend == BlendMode::Multi,
                        });
                    } else {
                        push_instance(
                            &mut instances,
                            &mut actions,
                            instance,
                            kind,
                            bind,
                            *filter as u8,
                        );
                    }
                }
            }
        }

        let instance_buffer = if instances.is_empty() {
            None
        } else {
            Some(
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("instances"),
                        contents: bytemuck::cast_slice(&instances),
                        usage: wgpu::BufferUsages::VERTEX,
                    }),
            )
        };

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        // Start from transparent.
        {
            let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.target_views[0],
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }
        let mut current = 0usize;
        // One render pass for a whole run of draws: every pass loads and stores
        // the full target, so one pass per draw is one full-frame round trip per draw.
        let mut index = 0;
        while index < actions.len() {
            match &actions[index] {
                Action::Fill(color) => {
                    let _fill = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("fill"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &self.target_views[current],
                            resolve_target: None,
                            depth_slice: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: color[0],
                                    g: color[1],
                                    b: color[2],
                                    a: color[3],
                                }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    index += 1;
                }
                Action::Draw {
                    kind: PipelineKind::Read,
                    bind,
                    filter,
                    first,
                    count,
                    read_multiply,
                } => {
                    let Some(buffer) = &instance_buffer else {
                        index += 1;
                        continue;
                    };
                    // Copy the current target into the other one so the
                    // pixels outside the quad survive, then draw sampling
                    // the current target.
                    self.ensure_second_target();
                    let other = 1 - current;
                    encoder.copy_texture_to_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.targets[current],
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.targets[other],
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::Extent3d {
                            width: self.width,
                            height: self.height,
                            depth_or_array_layers: 1,
                        },
                    );
                    let pipeline = if *read_multiply {
                        &self.read_multiply_pipeline
                    } else {
                        &self.read_screen_pipeline
                    };
                    if let Some(entry) = self.textures.get(bind) {
                        let mut read = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("read dst"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &self.target_views[other],
                                resolve_target: None,
                                depth_slice: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Load,
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        read.set_pipeline(pipeline);
                        read.set_bind_group(0, &entry.bind_groups[*filter as usize], &[]);
                        read.set_bind_group(1, &self.read_bind_groups[current], &[]);
                        read.set_vertex_buffer(0, buffer.slice(..));
                        read.draw(0..6, *first..*first + *count);
                    }
                    current = other;
                    index += 1;
                }
                Action::Draw { .. } => {
                    let Some(buffer) = &instance_buffer else {
                        index += 1;
                        continue;
                    };
                    // The run of draws with no fill or destination read in between.
                    let end = actions[index..]
                        .iter()
                        .position(|action| {
                            !matches!(action, Action::Draw { kind, .. } if *kind != PipelineKind::Read)
                        })
                        .map_or(actions.len(), |run| index + run);
                    {
                        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                            label: Some("draw"),
                            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                view: &self.target_views[current],
                                resolve_target: None,
                                depth_slice: None,
                                ops: wgpu::Operations {
                                    load: wgpu::LoadOp::Load,
                                    store: wgpu::StoreOp::Store,
                                },
                            })],
                            depth_stencil_attachment: None,
                            timestamp_writes: None,
                            occlusion_query_set: None,
                            multiview_mask: None,
                        });
                        for action in &actions[index..end] {
                            let Action::Draw {
                                kind,
                                bind,
                                filter,
                                first,
                                count,
                                ..
                            } = action
                            else {
                                continue;
                            };
                            if let Some(entry) = self.textures.get(bind) {
                                pass.set_pipeline(&self.pipelines[kind]);
                                pass.set_bind_group(0, &entry.bind_groups[*filter as usize], &[]);
                                pass.set_vertex_buffer(0, buffer.slice(..));
                                pass.draw(0..6, *first..*first + *count);
                            }
                        }
                    }
                    index = end;
                }
            }
        }

        self.queue.submit(Some(encoder.finish()));
        // Bound the cache: the least recently used textures are evicted above
        // the budget, but never one this frame drew (its tick is above
        // `frame_first`), so a long-running presenter cannot grow without limit
        // and an in-use texture is never dropped and re-uploaded next frame.
        self.trim_texture_cache(frame_first);
        current
    }

    /// Copy the composed target back to the host as premultiplied ARGB pixels.
    fn read_back(&mut self, current: usize) -> Vec<u32> {
        let bytes_per_row = align_row(self.width * 4);
        let size = (bytes_per_row * self.height) as u64;
        if self
            .readback
            .as_ref()
            .is_none_or(|buffer| buffer.size() < size)
        {
            self.readback = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
        }
        let readback = self.readback.as_ref().unwrap();
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.targets[current],
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = readback.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: None,
            })
            .unwrap();
        let _ = receiver.recv();
        let data = slice.get_mapped_range().unwrap();
        let mut pixels = vec![0u32; (self.width * self.height) as usize];
        for y in 0..self.height as usize {
            for x in 0..self.width as usize {
                let index = y * bytes_per_row as usize + x * 4;
                let r = data[index] as u32;
                let g = data[index + 1] as u32;
                let b = data[index + 2] as u32;
                let a = data[index + 3] as u32;
                pixels[y * self.width as usize + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
        drop(data);
        readback.unmap();
        pixels
    }

    /// Drops the window surface (the window handle is released by its owner).
    pub fn detach_surface(&mut self) {
        self.surface = None;
    }

    /// Stretches the presented frame to the surface instead of letterboxing it.
    pub fn set_present_stretch(&mut self, stretch: bool) {
        self.present_stretch = stretch;
    }

    /// Resizes the window surface (its configuration must match the window).
    pub fn resize_surface(&mut self, width: u32, height: u32) {
        let Some(state) = self.surface.as_mut() else {
            return;
        };
        if state.config.width == width.max(1) && state.config.height == height.max(1) {
            return;
        }
        state.config.width = width.max(1);
        state.config.height = height.max(1);
        state.surface.configure(&self.device, &state.config);
    }

    /// Replays the recorded frame and presents it on the window surface.
    /// Returns false when there is no surface or the swapchain cannot present.
    pub fn present(&mut self, recorder: &GpuFrameRecorder) -> bool {
        let Some(config) = self.surface.as_ref().map(|state| state.config.clone()) else {
            return false;
        };
        let current = self.compose(recorder);
        let frame = match self.surface.as_ref().unwrap().surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            _ => return false,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.draw_present(&view, config.format, (config.width, config.height), current);
        self.queue.present(frame);
        true
    }

    /// Draws the composed target `source` onto `view` (`target` pixels) with
    /// the CPU blit's letterbox fit and nearest sampling.
    fn draw_present(
        &mut self,
        view: &wgpu::TextureView,
        format: wgpu::TextureFormat,
        target: (u32, u32),
        source: usize,
    ) {
        if self.present.format != Some(format) {
            let shader = self
                .device
                .create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("present shader"),
                    source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(PRESENT_SHADER)),
                });
            let layout = self
                .device
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("present pipeline layout"),
                    bind_group_layouts: &[Some(&self.present.bind_group_layout)],
                    immediate_size: 0,
                });
            let pipeline = self
                .device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("present pipeline"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some("fs_main"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    multiview_mask: None,
                    cache: None,
                });
            self.present.pipeline = Some(pipeline);
            self.present.format = Some(format);
        }
        let fit = present_fit((self.width, self.height), target);
        // STRETCH fills the surface (the CPU path's STRETCH stage), the default
        // keeps the CPU blit's centred letterbox.
        let (scale_x, scale_y, left, top, dest_w, dest_h) = if self.present_stretch {
            (
                target.0 as f32 / self.width as f32,
                target.1 as f32 / self.height as f32,
                0.0,
                0.0,
                target.0 as f32,
                target.1 as f32,
            )
        } else {
            (
                fit.scale,
                fit.scale,
                fit.left as f32,
                fit.top as f32,
                fit.width as f32,
                fit.height as f32,
            )
        };
        self.queue.write_buffer(
            &self.present.uniform,
            0,
            bytemuck::cast_slice(&[
                scale_x,
                left,
                top,
                dest_w,
                dest_h,
                self.width as f32,
                self.height as f32,
                scale_y,
            ]),
        );
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("present bind group"),
            layout: &self.present.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&self.target_views[source]),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.present.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.present.uniform.as_entire_binding(),
                },
            ],
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(self.present.pipeline.as_ref().unwrap());
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
    }
}

/// The wgpu instance of this platform: Android needs its display handle for
/// surface creation (wgpu 31 refuses a raw window without one).
fn new_instance() -> wgpu::Instance {
    #[cfg(target_os = "android")]
    {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(
            Box::new(AndroidDisplay),
        ))
    }
    #[cfg(not(target_os = "android"))]
    {
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env())
    }
}

/// Android's display handle. wgpu requires the display to be `Send + Sync`,
/// which the raw handle enum is not (it also holds Wayland's pointer), so the
/// empty Android handle is wrapped here.
#[cfg(target_os = "android")]
#[derive(Debug)]
struct AndroidDisplay;

#[cfg(target_os = "android")]
impl wgpu::rwh::HasDisplayHandle for AndroidDisplay {
    fn display_handle(&self) -> Result<wgpu::rwh::DisplayHandle<'_>, wgpu::rwh::HandleError> {
        Ok(wgpu::rwh::DisplayHandle::android())
    }
}

/// The best available adapter, optionally one that can present to `surface`.
fn request_adapter(
    instance: &wgpu::Instance,
    compatible: Option<&wgpu::Surface<'_>>,
) -> Option<wgpu::Adapter> {
    let request = |fallback: bool| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: compatible,
            force_fallback_adapter: fallback,
            ..Default::default()
        }))
        .ok()
    };
    request(false).or_else(|| request(true))
}

#[cfg(target_os = "android")]
fn raw_window_android(
    window: std::ptr::NonNull<core::ffi::c_void>,
) -> Option<wgpu::rwh::RawWindowHandle> {
    Some(wgpu::rwh::RawWindowHandle::AndroidNdk(
        wgpu::rwh::AndroidNdkWindowHandle::new(window),
    ))
}

#[cfg(not(target_os = "android"))]
fn raw_window_android(
    _window: std::ptr::NonNull<core::ffi::c_void>,
) -> Option<wgpu::rwh::RawWindowHandle> {
    None
}

#[cfg(target_os = "android")]
fn raw_display_android() -> Option<wgpu::rwh::RawDisplayHandle> {
    Some(wgpu::rwh::RawDisplayHandle::Android(
        wgpu::rwh::AndroidDisplayHandle::new(),
    ))
}

#[cfg(not(target_os = "android"))]
fn raw_display_android() -> Option<wgpu::rwh::RawDisplayHandle> {
    None
}

/// One full-screen composition target. A second one is created only when a
/// blend that reads the destination (multiply/screen) first appears: a
/// ping-pong pair costs two 1080p RGBA8 textures, and most screens never need
/// the second.
fn make_target(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("target"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn make_read_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("destination bind group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: wgpu::BindingResource::TextureView(view),
        }],
    })
}

fn upload_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &Texture,
) -> (wgpu::Texture, wgpu::TextureView) {
    let width = texture.width.max(1) as u32;
    let height = texture.height.max(1) as u32;
    let gpu_texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("skin texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        // The frame is ARGB in a u32 (little-endian bytes B, G, R, A), which is
        // exactly BGRA: the upload is the texture's own bytes, with no
        // per-pixel swizzle (the shader still samples R, G, B, A).
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &gpu_texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&texture.pixels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let view = gpu_texture.create_view(&wgpu::TextureViewDescriptor::default());
    (gpu_texture, view)
}

fn argb_components(color: u32) -> [u32; 4] {
    [
        color >> 24,
        (color >> 16) & 255,
        (color >> 8) & 255,
        color & 255,
    ]
}

fn make_present_pass(device: &wgpu::Device) -> PresentPass {
    let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("present layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    });
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        ..Default::default()
    });
    let uniform = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("present uniforms"),
        size: 32,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    PresentPass {
        pipeline: None,
        format: None,
        bind_group_layout,
        sampler,
        uniform,
    }
}

fn push_instance(
    instances: &mut Vec<Instance>,
    actions: &mut Vec<Action>,
    instance: Instance,
    kind: PipelineKind,
    bind: usize,
    filter: u8,
) {
    let first = instances.len() as u32;
    instances.push(instance);
    if let Some(Action::Draw {
        kind: last_kind,
        bind: last_bind,
        filter: last_filter,
        first: last_first,
        count,
        ..
    }) = actions.last_mut()
    {
        if *last_kind == kind
            && *last_bind == bind
            && *last_filter == filter
            && *last_first + *count == first
        {
            *count += 1;
            return;
        }
    }
    actions.push(Action::Draw {
        kind,
        bind,
        filter,
        first,
        count: 1,
        read_multiply: false,
    });
}

/// Runtime switch for the GPU lane overlay. Off by default: the CPU path is
/// the reference until every screen matches. `TJA_POCKET_GPU=1` enables it on
/// desktop builds; Android can call [`set_enabled`] from the shell.
static ENABLED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn set_enabled(enabled: bool) {
    ENABLED.store(
        if enabled { 2 } else { 1 },
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub fn enabled() -> bool {
    match ENABLED.load(std::sync::atomic::Ordering::Relaxed) {
        2 => true,
        1 => false,
        _ => {
            let enabled = matches!(
                std::env::var("TJA_POCKET_GPU").as_deref(),
                Ok("1") | Ok("true") | Ok("on")
            );
            ENABLED.store(
                if enabled { 2 } else { 1 },
                std::sync::atomic::Ordering::Relaxed,
            );
            enabled
        }
    }
}

thread_local! {
    static RENDERER: std::cell::RefCell<Option<GpuRenderer>> =
        const { std::cell::RefCell::new(None) };
}

/// Replay a recorded frame on this thread's GPU renderer. `None` when no
/// adapter is available, in which case the caller keeps the CPU path.
pub fn render(recorder: &GpuFrameRecorder) -> Option<Vec<u32>> {
    RENDERER.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = GpuRenderer::new();
        }
        slot.as_mut().map(|renderer| renderer.render(recorder))
    })
}

#[cfg(test)]
mod port_shader_check;
#[cfg(test)]
mod present_tests;
