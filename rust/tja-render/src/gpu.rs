//! GPU draw list recorded by [`crate::Frame`] when it is backed by a
//! [`GpuFrameRecorder`].
//!
//! The recorder keeps the CPU rasterizer as the reference implementation: the
//! same drawing calls produce either pixels (CPU) or this ordered command list
//! (GPU). `tja-render-gpu` replays the list with wgpu. Keeping the list in this
//! crate avoids a dependency cycle: `tja-render-gpu` depends on `tja-render`,
//! never the other way round.

use crate::{BlendMode, Texture};

/// Texture sampling requested by the drawing call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuFilter {
    Nearest,
    Linear,
}

/// Destination quad in frame pixels. A zero rotation is the axis-aligned blit
/// (the center is then the rectangle center).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuSpriteDst {
    pub center_x: f32,
    pub center_y: f32,
    pub width: f32,
    pub height: f32,
    pub rotation_degrees: f32,
    pub flip_x: bool,
}

/// One recorded drawing operation.
#[derive(Clone, Debug)]
pub enum GpuCommand {
    /// Whole frame replaced by `color` (already premultiplied by the rasterizer
    /// contract; the GPU path premultiplies in the shader).
    Fill { color: u32 },
    /// Integer pixel rectangle, `x..x+w`, `y..y+h`.
    SolidRect {
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
        opacity: f32,
    },
    /// Scanline circle with the CPU rasterizer's hard edge.
    Circle {
        cx: f32,
        cy: f32,
        radius: f32,
        color: u32,
        opacity: f32,
    },
    /// Single pixel.
    Set {
        x: i32,
        y: i32,
        color: u32,
        opacity: f32,
    },
    /// Textured quad. `src` is `[x, y, w, h]` in source texels.
    Sprite {
        texture: Texture,
        src: [f32; 4],
        dst: GpuSpriteDst,
        opacity: f32,
        tint: Option<u32>,
        blend: BlendMode,
        filter: GpuFilter,
        /// The quad is a rasterized text layer (see `font.rs`), not a skin image.
        text: bool,
    },
}

/// A command and the scissor rectangle active when it was recorded
/// (`[x0, y0, x1, y1]`, exclusive end, frame pixels).
#[derive(Clone, Debug)]
pub struct GpuDraw {
    pub command: GpuCommand,
    pub clip: Option<[i32; 4]>,
}

/// Ordered command list for one frame.
#[derive(Clone, Debug, Default)]
pub struct GpuFrameRecorder {
    pub draws: Vec<GpuDraw>,
    pub width: usize,
    pub height: usize,
}

impl GpuFrameRecorder {
    pub fn new(width: usize, height: usize) -> GpuFrameRecorder {
        GpuFrameRecorder {
            draws: Vec::new(),
            width,
            height,
        }
    }

    pub fn push(&mut self, command: GpuCommand, clip: Option<[i32; 4]>) {
        self.draws.push(GpuDraw { command, clip });
    }

    pub fn clear(&mut self) {
        self.draws.clear();
    }

    /// Counts by drawing category, for the screen-by-screen report.
    pub fn summary(&self) -> GpuFrameSummary {
        let mut summary = GpuFrameSummary {
            total: self.draws.len(),
            ..Default::default()
        };
        for draw in &self.draws {
            match &draw.command {
                GpuCommand::Fill { .. } => summary.fills += 1,
                GpuCommand::SolidRect { .. } => summary.rects += 1,
                GpuCommand::Circle { .. } => summary.circles += 1,
                GpuCommand::Set { .. } => summary.sets += 1,
                GpuCommand::Sprite {
                    src,
                    dst,
                    blend,
                    filter,
                    text,
                    ..
                } => {
                    summary.sprites += 1;
                    if *text {
                        summary.text_sprites += 1;
                    }
                    if *filter == GpuFilter::Linear {
                        summary.linear_sprites += 1;
                    } else {
                        summary.nearest_sprites += 1;
                    }
                    if (dst.width - src[2]).abs() > 0.01 || (dst.height - src[3]).abs() > 0.01 {
                        summary.scaled_sprites += 1;
                    }
                    if *blend != BlendMode::Normal {
                        summary.blended_sprites += 1;
                    }
                }
            }
        }
        summary
    }
}

/// One frame's drawing counts, see [`GpuFrameRecorder::summary`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuFrameSummary {
    pub total: usize,
    pub fills: usize,
    pub rects: usize,
    pub circles: usize,
    pub sets: usize,
    pub sprites: usize,
    pub text_sprites: usize,
    pub nearest_sprites: usize,
    pub linear_sprites: usize,
    /// Sprites whose destination size differs from the source rectangle.
    pub scaled_sprites: usize,
    pub blended_sprites: usize,
}
