//! CANVAS (LuaCanvasFunc / LuaCanvas): a writable RGBA surface that a script edits pixel by pixel and
//! then draws like a texture. Mirrors `OpenTaiko/src/Lua/Classes/LuaCanvas.cs`; `C#:<n>` references
//! give that file's line numbers.
//!
//! The pixels are straight-alpha RGBA bytes, row-major from the top-left, as in the C# `_buf`.
//! `Upload` converts them to an ARGB `Texture` and publishes it as the handle's image, so a canvas
//! draws through the shared texture surface and shows its last uploaded pixels. The C# class has no
//! pixel read-back, and neither does this one.
//!
//! Not ported: the C# `_writes` counter (read by C# writers only, not by Lua) and the render-scaled
//! constructor (`pixelW` / `logicalW`, which C# reaches only from its own code; CANVAS:CreateCanvas
//! always makes a 1:1 canvas). `Dispose` is the texture one: it drops the image, and the buffer
//! stays allocated but unused.

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;

use mlua::{AnyUserData, Lua, Result, Table, UserData, UserDataFields, UserDataMethods, Value};
use tja_render::Texture;

use super::texture::{
    add_texture_fields, add_texture_methods, AsTexture, LuaTexture, TextureState,
};
use crate::ctx::Ctx;
use crate::world::World;

/// C# sizes the buffer with an `int` (`_w * _h * 4`, :41), so a larger canvas fails there.
const MAX_BYTES: u64 = i32::MAX as u64;

/// One straight-alpha pixel: `[r, g, b, a]`.
type Rgba = [u8; 4];
/// An inclusive dirty rectangle `(x0, y0, x1, y1)`.
type Rect = (i64, i64, i64, i64);

pub struct LuaCanvas {
    texture: LuaTexture,
    state: RefCell<Pixels>,
}

crate::single_thread!(LuaCanvas);
// mlua's userdata storage requires `Sync` as well (same single-thread contract as `Send`).
unsafe impl Sync for LuaCanvas {}

/// The C# fields behind the pixels: `_buf`, `_w`/`_h`, `_dirty` with its rectangle, `_released`.
struct Pixels {
    w: i64,
    h: i64,
    /// Empty while released (`Upload(release)`).
    buf: Vec<Rgba>,
    /// `_dirty` and its rectangle; `None` is clean.
    dirty: Option<Rect>,
    released: bool,
}

/// What a shape call paints with (`ShapeStyle`, :294-300). Colours stay as the raw call values: C#
/// keeps them unclamped (:310), and `BlendPixel` casts them to bytes where it writes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    mode: Mode,
    soft: f64,
    /// The colour at the top edge (or everywhere when there is no gradient).
    top: [f64; 4],
    bottom: [f64; 4],
    gradient: bool,
    from_y: f64,
    to_y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Over,
    Replace,
    Cut,
}

impl LuaCanvas {
    /// `new LuaCanvas(w, h)` (:31-48): transparent, with its texture created at once.
    fn new(world: &Rc<World>, width: i64, height: i64) -> Result<LuaCanvas> {
        let bytes = (width as u64)
            .checked_mul(height as u64)
            .and_then(|n| n.checked_mul(4));
        if bytes.is_none_or(|n| n > MAX_BYTES) {
            return Err(mlua::Error::RuntimeError(format!(
                "CANVAS:CreateCanvas: {width}x{height} is too large"
            )));
        }
        let len = (width * height) as usize;
        let mut buf = Vec::new();
        buf.try_reserve_exact(len).map_err(|_| {
            mlua::Error::RuntimeError(format!(
                "CANVAS:CreateCanvas: not enough memory for {width}x{height}"
            ))
        })?;
        buf.resize(len, [0; 4]);
        let image = Texture::from_argb(width as usize, height as usize, vec![0; len]);
        image.set_report_origin(tja_render::TextureOrigin::Canvas);
        crate::api::texture::count_origin(crate::api::texture::Origin::Canvas);
        let texture = LuaTexture::new(world, TextureState::with_image(image));
        let pixels = Pixels {
            w: width,
            h: height,
            buf,
            dirty: None,
            released: false,
        };
        Ok(LuaCanvas {
            texture,
            state: RefCell::new(pixels),
        })
    }

    /// `Upload()` (:233-239): publishes the pixels when something changed. A disposed canvas has no
    /// image to publish to, so it stays dirty, as `_texture == null` leaves it in C#.
    fn upload(&self) {
        let mut pixels = self.state.borrow_mut();
        if pixels.dirty.is_none() || self.texture.image().is_none() {
            return;
        }
        let argb: Vec<u32> = pixels
            .buf
            .iter()
            .map(|&[r, g, b, a]| u32::from_be_bytes([a, r, g, b]))
            .collect();
        let image = Texture::from_argb(pixels.w as usize, pixels.h as usize, argb);
        image.set_report_origin(tja_render::TextureOrigin::Canvas);
        self.texture.set_image(Some(image));
        pixels.dirty = None;
    }

    /// `Upload(options)` (:244-251): ExtendEdges first if asked, then upload, then release the CPU copy.
    fn upload_with(&self, extend_edges: bool, release: bool) {
        if extend_edges {
            self.state.borrow_mut().extend_edges();
        }
        self.upload();
        if release {
            let mut pixels = self.state.borrow_mut();
            if !pixels.released && pixels.dirty.is_none() && self.texture.image().is_some() {
                pixels.buf = Vec::new();
                pixels.released = true;
            }
        }
    }

    /// `CopyFrom(other)` (:218-223). Copying into itself only marks it dirty (the buffer is the same).
    fn copy_from(&self, other: &LuaCanvas) {
        if std::ptr::eq(self, other) {
            let mut pixels = self.state.borrow_mut();
            if !pixels.released {
                pixels.mark_all();
            }
            return;
        }
        let source = other.state.borrow();
        let mut target = self.state.borrow_mut();
        if source.released || source.w != target.w || source.h != target.h {
            return;
        }
        target.ensure_buf();
        target.buf.copy_from_slice(&source.buf);
        target.mark_all();
    }

    /// `PasteTexture` / `PasteTextureTransformed` (:145-156): pastes `source` with its top-left (or
    /// centre) at (x, y).
    fn paste(&self, source: &Texture, x: i64, y: i64, scale: f32, rotation: f32, anchor: &str) {
        self.state
            .borrow_mut()
            .paste(source, x, y, scale, rotation, anchor);
    }
}

impl Pixels {
    fn index(&self, x: i64, y: i64) -> usize {
        (y * self.w + x) as usize
    }

    /// `MarkDirty` (:50-60).
    fn mark_dirty(&mut self, x0: i64, y0: i64, x1: i64, y1: i64) {
        self.dirty = Some(match self.dirty {
            None => (x0, y0, x1, y1),
            Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
        });
    }

    fn mark_all(&mut self) {
        self.mark_dirty(0, 0, self.w - 1, self.h - 1);
    }

    /// `EnsureBuf` (:64-69): a released canvas starts a new transparent buffer, uploaded whole.
    fn ensure_buf(&mut self) {
        if !self.released {
            return;
        }
        self.buf = vec![[0; 4]; (self.w * self.h) as usize];
        self.released = false;
        self.mark_all();
    }

    /// `SetPixel` (:72-78). Out-of-range coordinates are ignored.
    fn set_pixel(&mut self, x: i64, y: i64, colour: Rgba) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        self.ensure_buf();
        let i = self.index(x, y);
        self.buf[i] = colour;
        self.mark_dirty(x, y, x, y);
    }

    /// `FillRect` (:81-96), clipped to the canvas.
    fn fill_rect(&mut self, x: i64, y: i64, width: i64, height: i64, colour: Rgba) {
        if width <= 0 || height <= 0 {
            return;
        }
        let x0 = x.max(0);
        let y0 = y.max(0);
        let x1 = (x + width).min(self.w);
        let y1 = (y + height).min(self.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        self.ensure_buf();
        for yy in y0..y1 {
            let start = self.index(x0, yy);
            self.buf[start..start + (x1 - x0) as usize].fill(colour);
        }
        self.mark_dirty(x0, y0, x1 - 1, y1 - 1);
    }

    /// `Clear` (:214).
    fn clear(&mut self, colour: Rgba) {
        let (w, h) = (self.w, self.h);
        self.fill_rect(0, 0, w, h, colour);
    }

    /// `ClearTransparent` (:226-230).
    fn clear_transparent(&mut self) {
        self.ensure_buf();
        self.buf.fill([0; 4]);
        self.mark_all();
    }

    /// `FillCircle` (:99-124): a hard-edged disc, each row's span from the integer square root.
    fn fill_circle(&mut self, cx: i64, cy: i64, radius: i32, colour: Rgba) {
        if radius < 0 {
            return;
        }
        self.ensure_buf();
        let r = i64::from(radius);
        // C# computes `radius * radius` as an int (:103), so it wraps for radii above 46340.
        let r2 = i64::from(radius.wrapping_mul(radius));
        let y0 = (cy - r).max(0);
        let y1 = (cy + r).min(self.h - 1);
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (self.w, self.h, -1i64, -1i64);
        for yy in y0..=y1 {
            let dy = yy - cy;
            let span = r2 - dy * dy;
            if span < 0 {
                continue;
            }
            let half = (span as f64).sqrt() as i64;
            let x0 = (cx - half).max(0);
            let x1 = (cx + half).min(self.w - 1);
            if x1 < x0 {
                continue;
            }
            for xx in x0..=x1 {
                let i = self.index(xx, yy);
                self.buf[i] = colour;
            }
            min_x = min_x.min(x0);
            min_y = min_y.min(yy);
            max_x = max_x.max(x1);
            max_y = max_y.max(yy);
        }
        if max_x >= 0 {
            self.mark_dirty(min_x, min_y, max_x, max_y);
        }
    }

    /// `StrokeLine` (:130-138): discs stamped every half radius along the segment.
    fn stroke_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, radius: i32, colour: Rgba) {
        // C# `dx * dx + dy * dy` is an int expression (:131-132), so it wraps.
        let dx = x1.wrapping_sub(x0);
        let dy = y1.wrapping_sub(y0);
        let d2 = dx.wrapping_mul(dx).wrapping_add(dy.wrapping_mul(dy));
        let dist = f64::from(d2).sqrt();
        let steps = ((dist / (f64::from(radius) * 0.5).max(1.0)) as i64).max(1);
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let cx = (f64::from(x0) + f64::from(dx) * t).round_ties_even() as i64;
            let cy = (f64::from(y0) + f64::from(dy) * t).round_ties_even() as i64;
            self.fill_circle(cx, cy, radius, colour);
        }
    }

    /// `PasteTextureTransformed` (:155-211). Nearest-neighbour sampling, straight-alpha blend onto the
    /// canvas's own pixels (the destination colour is not premultiplied, as in C#).
    fn paste(
        &mut self,
        source: &Texture,
        x: i64,
        y: i64,
        scale: f32,
        rotation_deg: f32,
        anchor: &str,
    ) {
        let scale = f64::from(scale);
        if scale <= 0.0 {
            return;
        }
        let (sw, sh) = (source.width as i64, source.height as i64);
        if sw <= 0 || sh <= 0 {
            return;
        }
        let center = anchor.to_lowercase() == "center";
        let (ox, oy) = (x as f64, y as f64);
        let (pvx, pvy) = if center {
            (sw as f64 * 0.5, sh as f64 * 0.5)
        } else {
            (0.0, 0.0)
        };
        let rad = f64::from(rotation_deg) * PI / 180.0;
        let (cs, sn) = (rad.cos(), rad.sin());

        // destination bounding box: the four source corners, transformed (:170-179)
        let corner = |u: f64, v: f64| {
            let rx = (u - pvx) * scale;
            let ry = (v - pvy) * scale;
            (ox + (rx * cs - ry * sn), oy + (rx * sn + ry * cs))
        };
        let corners = [
            corner(0.0, 0.0),
            corner(sw as f64, 0.0),
            corner(0.0, sh as f64),
            corner(sw as f64, sh as f64),
        ];
        let min_x = corners.iter().map(|c| c.0).fold(f64::INFINITY, f64::min);
        let max_x = corners
            .iter()
            .map(|c| c.0)
            .fold(f64::NEG_INFINITY, f64::max);
        let min_y = corners.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
        let max_y = corners
            .iter()
            .map(|c| c.1)
            .fold(f64::NEG_INFINITY, f64::max);
        let bx0 = (min_x.floor() as i64).max(0);
        let by0 = (min_y.floor() as i64).max(0);
        let bx1 = (max_x.ceil() as i64).min(self.w - 1);
        let by1 = (max_y.ceil() as i64).min(self.h - 1);
        if bx1 < bx0 || by1 < by0 {
            return;
        }
        self.ensure_buf();

        let inv = 1.0 / scale;
        for py in by0..=by1 {
            for px in bx0..=bx1 {
                // inverse transform, destination pixel centre back to source space (:189-193)
                let ddx = (px as f64 + 0.5) - ox;
                let ddy = (py as f64 + 0.5) - oy;
                let ux = (ddx * cs + ddy * sn) * inv + pvx;
                let uy = (-ddx * sn + ddy * cs) * inv + pvy;
                let su = ux.floor() as i64;
                let sv = uy.floor() as i64;
                if su < 0 || su >= sw || sv < 0 || sv >= sh {
                    continue;
                }
                let texel = source.pixels[(sv * sw + su) as usize];
                let sa = (texel >> 24) as i32;
                if sa == 0 {
                    continue;
                }
                let src = [
                    ((texel >> 16) & 0xFF) as f64,
                    ((texel >> 8) & 0xFF) as f64,
                    (texel & 0xFF) as f64,
                ];
                let i = self.index(px, py);
                if sa >= 255 {
                    self.buf[i] = [src[0] as u8, src[1] as u8, src[2] as u8, 255];
                } else {
                    // (:202-206): `(byte)` truncates, and the alpha is capped at 255
                    let a = f64::from(sa) / 255.0;
                    let ia = 1.0 - a;
                    let dst = self.buf[i];
                    self.buf[i] = [
                        (src[0] * a + f64::from(dst[0]) * ia) as u8,
                        (src[1] * a + f64::from(dst[1]) * ia) as u8,
                        (src[2] * a + f64::from(dst[2]) * ia) as u8,
                        (f64::from(sa) + f64::from(dst[3]) * ia).min(255.0) as u8,
                    ];
                }
            }
        }
        self.mark_dirty(bx0, by0, bx1, by1);
    }

    /// `ExtendEdges` (:534-558): each transparent pixel next to a visible one takes the
    /// alpha-weighted average colour of its visible neighbours and stays transparent.
    fn extend_edges(&mut self) {
        self.ensure_buf();
        let (mut x0, mut y0, mut x1, mut y1) = (0, 0, self.w - 1, self.h - 1);
        if let Some((dx0, dy0, dx1, dy1)) = self.dirty {
            x0 = (dx0 - 1).max(0);
            y0 = (dy0 - 1).max(0);
            x1 = (dx1 + 1).min(self.w - 1);
            y1 = (dy1 + 1).min(self.h - 1);
        }
        let (mut bx0, mut by0, mut bx1, mut by1) = (self.w, self.h, -1i64, -1i64);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let i = self.index(x, y);
                if self.buf[i][3] != 0 {
                    continue;
                }
                let (mut sr, mut sg, mut sb, mut sw) = (0.0, 0.0, 0.0, 0.0);
                for ny in (y - 1).max(0)..=(y + 1).min(self.h - 1) {
                    for nx in (x - 1).max(0)..=(x + 1).min(self.w - 1) {
                        let n = self.buf[self.index(nx, ny)];
                        let na = f64::from(n[3]);
                        if na == 0.0 {
                            continue;
                        }
                        sr += f64::from(n[0]) * na;
                        sg += f64::from(n[1]) * na;
                        sb += f64::from(n[2]) * na;
                        sw += na;
                    }
                }
                if sw <= 0.0 {
                    continue;
                }
                self.buf[i][0] = byte_round(sr / sw);
                self.buf[i][1] = byte_round(sg / sw);
                self.buf[i][2] = byte_round(sb / sw);
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x);
                by1 = by1.max(y);
            }
        }
        if bx1 >= 0 {
            self.mark_dirty(bx0, by0, bx1, by1);
        }
    }

    /// `BlendPixel` (:336-366): blends `colour` into pixel `i`, covering `cov` of it.
    fn blend_pixel(&mut self, i: usize, colour: [f64; 4], cov: f64, mode: Mode) {
        let [r, g, b, a] = colour;
        let dst = self.buf[i];
        let sa = a / 255.0 * cov;
        let da = f64::from(dst[3]) / 255.0;
        if mode == Mode::Cut {
            // erases: the alpha drops by the shape's alpha times the coverage (:339-342)
            if sa <= 0.0 {
                return;
            }
            self.buf[i][3] = byte_round((da * (1.0 - sa)).clamp(0.0, 1.0) * 255.0);
            return;
        }
        let (oa, or, og, ob) = if mode == Mode::Replace {
            // a coverage-weighted swap in premultiplied colour, so the edge keeps the shape's colour (:347-352)
            let fa = a / 255.0;
            let oa = da + (fa - da) * cov;
            if oa <= 0.0 {
                self.buf[i][3] = 0;
                return;
            }
            let mix = |d: u8, c: f64| (f64::from(d) * da + (c * fa - f64::from(d) * da) * cov) / oa;
            (oa, mix(dst[0], r), mix(dst[1], g), mix(dst[2], b))
        } else {
            if sa <= 0.0 {
                return;
            }
            // full cover writes the colour as is, without the blend (:355)
            if sa >= 0.999 {
                self.buf[i] = [byte_round(r), byte_round(g), byte_round(b), 255];
                return;
            }
            let k = da * (1.0 - sa);
            let oa = sa + k;
            let mix = |d: u8, c: f64| (c * sa + f64::from(d) * k) / oa;
            (oa, mix(dst[0], r), mix(dst[1], g), mix(dst[2], b))
        };
        self.buf[i] = [
            byte_round(or.clamp(0.0, 255.0)),
            byte_round(og.clamp(0.0, 255.0)),
            byte_round(ob.clamp(0.0, 255.0)),
            byte_round(oa.clamp(0.0, 1.0) * 255.0),
        ];
    }

    /// `FillDistance` (:369-385): every pixel near the box gets the coverage of the signed distance.
    fn fill_distance(
        &mut self,
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        style: &Style,
        sdf: impl Fn(f64, f64) -> f64,
    ) {
        let grow = style.soft * 0.5 + 1.0;
        let px0 = ((x0 - grow).floor() as i64).max(0);
        let py0 = ((y0 - grow).floor() as i64).max(0);
        let px1 = ((x1 + grow).ceil() as i64).min(self.w - 1);
        let py1 = ((y1 + grow).ceil() as i64).min(self.h - 1);
        if px1 < px0 || py1 < py0 {
            return;
        }
        self.ensure_buf();
        for py in py0..=py1 {
            let cy = py as f64 + 0.5;
            let colour = row_colour(style, cy);
            for px in px0..=px1 {
                let cov = coverage(sdf(px as f64 + 0.5, cy), style.soft);
                if cov > 0.0 {
                    let i = self.index(px, py);
                    self.blend_pixel(i, colour, cov, style.mode);
                }
            }
        }
        self.mark_dirty(px0, py0, px1, py1);
    }

    /// `FillRoundRect` (:399-416). `corners` = {topLeft, topRight, bottomRight, bottomLeft}.
    fn fill_round_rect(
        &mut self,
        [x, y, w, h]: [f64; 4],
        radius_per_corner: [f64; 4],
        style: &Style,
    ) {
        let (hx, hy) = (w * 0.5, h * 0.5);
        let (cx, cy) = (x + hx, y + hy);
        let lim = hx.min(hy);
        let [tl, tr, br, bl] = radius_per_corner.map(|r| r.clamp(0.0, lim));
        self.fill_distance(x, y, x + w, y + h, style, |px, py| {
            let dx = px - cx;
            let dy = py - cy;
            let rr = if dx > 0.0 {
                if dy > 0.0 {
                    br
                } else {
                    tr
                }
            } else if dy > 0.0 {
                bl
            } else {
                tl
            };
            let qx = dx.abs() - hx + rr;
            let qy = dy.abs() - hy + rr;
            let ox = qx.max(0.0);
            let oy = qy.max(0.0);
            (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rr
        });
    }

    /// `FillEllipse` (:424-430).
    fn fill_ellipse(&mut self, [x, y, w, h]: [f64; 4], style: &Style) {
        let (ax, ay) = (w * 0.5, h * 0.5);
        let (cx, cy) = (x + ax, y + ay);
        self.fill_distance(x, y, x + w, y + h, style, |px, py| {
            let dx = (px - cx).abs();
            let dy = (py - cy).abs();
            let k0 = (dx * dx / (ax * ax) + dy * dy / (ay * ay)).sqrt();
            let k1 = (dx * dx / (ax * ax * ax * ax) + dy * dy / (ay * ay * ay * ay)).sqrt();
            if k1 > 0.0 {
                k0 * (k0 - 1.0) / k1
            } else {
                -ax.min(ay)
            }
        });
    }

    /// `FillTriangle` (:436-457).
    fn fill_triangle(&mut self, p: [[f64; 2]; 3], style: &Style) {
        let [[x1, y1], [x2, y2], [x3, y3]] = p;
        let top = y1.min(y2).min(y3);
        let bottom = y1.max(y2).max(y3);
        let (e0x, e0y) = (x2 - x1, y2 - y1);
        let (e1x, e1y) = (x3 - x2, y3 - y2);
        let (e2x, e2y) = (x1 - x3, y1 - y3);
        let l0 = e0x * e0x + e0y * e0y;
        let l1 = e1x * e1x + e1y * e1y;
        let l2 = e2x * e2x + e2y * e2y;
        let area2 = e0x * e2y - e0y * e2x;
        // a flat triangle covers nothing (:442)
        if l0 <= 0.0 || l1 <= 0.0 || l2 <= 0.0 || area2.abs() < 1e-9 {
            return;
        }
        let sgn = if area2 > 0.0 { 1.0 } else { -1.0 };
        self.fill_distance(
            x1.min(x2).min(x3),
            top,
            x1.max(x2).max(x3),
            bottom,
            style,
            |px, py| {
                let v0x = px - x1;
                let v0y = py - y1;
                let v1x = px - x2;
                let v1y = py - y2;
                let v2x = px - x3;
                let v2y = py - y3;
                let t0 = ((v0x * e0x + v0y * e0y) / l0).clamp(0.0, 1.0);
                let t1 = ((v1x * e1x + v1y * e1y) / l1).clamp(0.0, 1.0);
                let t2 = ((v2x * e2x + v2y * e2y) / l2).clamp(0.0, 1.0);
                let q0x = v0x - e0x * t0;
                let q0y = v0y - e0y * t0;
                let q1x = v1x - e1x * t1;
                let q1y = v1y - e1y * t1;
                let q2x = v2x - e2x * t2;
                let q2y = v2y - e2y * t2;
                let d =
                    (q0x * q0x + q0y * q0y).min((q1x * q1x + q1y * q1y).min(q2x * q2x + q2y * q2y));
                let s0 = sgn * (v0x * e0y - v0y * e0x);
                let s1 = sgn * (v1x * e1y - v1y * e1x);
                let s2 = sgn * (v2x * e2y - v2y * e2x);
                let inside = s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0;
                if inside {
                    -d.sqrt()
                } else {
                    d.sqrt()
                }
            },
        );
    }

    /// `FillCapsule` (:463-474): a segment with round ends `radius` thick on each side.
    fn fill_capsule(&mut self, [x0, y0, x1, y1]: [f64; 4], radius: f64, style: &Style) {
        let top = y0.min(y1) - radius;
        let bottom = y0.max(y1) + radius;
        let (bx, by) = (x1 - x0, y1 - y0);
        let bb = bx * bx + by * by;
        self.fill_distance(
            x0.min(x1) - radius,
            top,
            x0.max(x1) + radius,
            bottom,
            style,
            |px, py| {
                let ax = px - x0;
                let ay = py - y0;
                let t = if bb > 0.0 {
                    ((ax * bx + ay * by) / bb).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let dx = ax - bx * t;
                let dy = ay - by * t;
                (dx * dx + dy * dy).sqrt() - radius
            },
        );
    }

    /// `FillPolygon` (:479-529): even-odd scanlines, five sub-rows per pixel row, exact coverage across.
    fn fill_polygon(&mut self, xs: &[f64], ys: &[f64], style: &Style) {
        let n = xs.len();
        let min_x = xs.iter().copied().fold(f64::INFINITY, f64::min);
        let max_x = xs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
        let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let px0 = (min_x.floor() as i64).max(0);
        let px1 = (max_x.ceil() as i64).min(self.w - 1);
        let py0 = (min_y.floor() as i64).max(0);
        let py1 = (max_y.ceil() as i64).min(self.h - 1);
        if px1 < px0 || py1 < py0 {
            return;
        }
        self.ensure_buf();
        const SUB: usize = 5;
        let mut acc = vec![0.0f64; (px1 - px0 + 2) as usize];
        let mut cross: Vec<f64> = Vec::new();
        for py in py0..=py1 {
            acc.fill(0.0);
            for s in 0..SUB {
                let yc = py as f64 + (s as f64 + 0.5) / SUB as f64;
                cross.clear();
                for i in 0..n {
                    let j = (i + 1) % n;
                    let (ya, yb) = (ys[i], ys[j]);
                    if (ya <= yc && yb > yc) || (yb <= yc && ya > yc) {
                        cross.push(xs[i] + (xs[j] - xs[i]) * (yc - ya) / (yb - ya));
                    }
                }
                cross.sort_by(f64::total_cmp);
                for pair in cross.as_chunks::<2>().0.iter() {
                    let xl = pair[0].max(px0 as f64);
                    let xr = pair[1].min((px1 + 1) as f64);
                    if xr <= xl {
                        continue;
                    }
                    let il = xl.floor() as i64;
                    let ir = xr.floor() as i64;
                    if il == ir {
                        acc[(il - px0) as usize] += (xr - xl) / SUB as f64;
                        continue;
                    }
                    acc[(il - px0) as usize] += (il as f64 + 1.0 - xl) / SUB as f64;
                    for xx in il + 1..ir {
                        acc[(xx - px0) as usize] += 1.0 / SUB as f64;
                    }
                    if ir <= px1 {
                        acc[(ir - px0) as usize] += (xr - ir as f64) / SUB as f64;
                    }
                }
            }
            let colour = row_colour(style, py as f64 + 0.5);
            for px in px0..=px1 {
                let cov = acc[(px - px0) as usize].min(1.0);
                if cov > 0.0 {
                    let i = self.index(px, py);
                    self.blend_pixel(i, colour, cov, style.mode);
                }
            }
        }
        self.mark_dirty(px0, py0, px1, py1);
    }
}

/// C# `(byte)Math.Round(v)` (:355, :362, :553): ties to even, then the unchecked byte cast.
fn byte_round(v: f64) -> u8 {
    (v.round_ties_even() as i64) as u8
}

/// `Coverage` (:329-333): how much of a pixel a shape covers, from the signed distance (negative inside)
/// of the pixel centre. A soft edge (>1) is a smoothstep across `soft` pixels.
fn coverage(d: f64, soft: f64) -> f64 {
    if soft <= 1.0 {
        return (0.5 - d).clamp(0.0, 1.0);
    }
    let t = (0.5 - d / soft).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `RowColour` (:387-393): the colour on row `y`, linearly interpolated between the two gradient ends.
fn row_colour(style: &Style, y: f64) -> [f64; 4] {
    if !style.gradient {
        return style.top;
    }
    let span = style.to_y - style.from_y;
    let t = if span > 0.0 {
        ((y - style.from_y) / span).clamp(0.0, 1.0)
    } else {
        0.0
    };
    std::array::from_fn(|k| style.top[k] + (style.bottom[k] - style.top[k]) * t)
}

/// C# `int` parameter (NLua converts a Lua number with `Convert.ToInt32`, ties to even). A value with no
/// int makes the call a no-op.
fn int(value: f64) -> Option<i32> {
    if !value.is_finite() {
        return None;
    }
    i32::try_from(value.round_ties_even() as i64).ok()
}

fn ints<const N: usize>(values: [f64; N]) -> Option<[i32; N]> {
    let mut out = [0; N];
    for (slot, value) in out.iter_mut().zip(values) {
        *slot = int(value)?;
    }
    Some(out)
}

/// The `(byte)` cast of a colour argument (:76): out-of-range channels wrap.
fn rgba([r, g, b, a]: [i32; 4]) -> Rgba {
    [r as u8, g as u8, b as u8, a as u8]
}

/// Shape colours keep the raw int values (:310).
fn raw_colour([r, g, b, a]: [i32; 4]) -> [f64; 4] {
    [f64::from(r), f64::from(g), f64::from(b), f64::from(a)]
}

/// C# `Num` (:302-305): `Convert.ToDouble`, or the fallback when the value does not convert.
fn num(value: &Value, fallback: f64) -> f64 {
    match value {
        Value::Integer(i) => *i as f64,
        Value::Number(n) => *n,
        Value::Boolean(b) => f64::from(u8::from(*b)),
        Value::String(s) => s
            .to_str()
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(fallback),
        _ => fallback,
    }
}

/// C# `Math.Max` (propagates NaN, unlike `f64::max`).
fn cs_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn field(options: &Table, key: &str) -> Result<Value> {
    options.get(key)
}

/// `options[index]` for an array-style entry (`bottom`, `radii`, `points`).
fn index(table: &Table, i: i64) -> Result<Value> {
    table.get(i)
}

/// `StyleOf` (:307-326). `top`/`bottom` are the defaults for the gradient span.
fn style_of(colour: [f64; 4], options: Option<&Table>, top: f64, bottom: f64) -> Result<Style> {
    let mut style = Style {
        mode: Mode::Over,
        soft: 1.0,
        top: colour,
        bottom: colour,
        gradient: false,
        from_y: top,
        to_y: bottom,
    };
    let Some(options) = options else {
        return Ok(style);
    };
    style.mode = match field(options, "mode")? {
        Value::String(s) => match s.to_str().map(|m| m.to_ascii_lowercase()) {
            Ok(m) if m == "replace" => Mode::Replace,
            Ok(m) if m == "cut" => Mode::Cut,
            _ => Mode::Over,
        },
        _ => Mode::Over,
    };
    style.soft = cs_max(num(&field(options, "soft")?, 1.0), 1.0);
    if let Value::Table(c) = field(options, "bottom")? {
        style.gradient = true;
        style.bottom = [
            num(&index(&c, 1)?, colour[0]),
            num(&index(&c, 2)?, colour[1]),
            num(&index(&c, 3)?, colour[2]),
            num(&index(&c, 4)?, 255.0),
        ];
    }
    style.from_y = num(&field(options, "fromY")?, top);
    style.to_y = num(&field(options, "toY")?, bottom);
    Ok(style)
}

/// The four corner radii of a rounded rectangle: `options.radii` or `radius` for each corner.
fn corner_radii(options: Option<&Table>, radius: f64) -> Result<[f64; 4]> {
    if let Some(options) = options {
        if let Value::Table(rad) = field(options, "radii")? {
            return Ok([
                num(&index(&rad, 1)?, radius),
                num(&index(&rad, 2)?, radius),
                num(&index(&rad, 3)?, radius),
                num(&index(&rad, 4)?, radius),
            ]);
        }
    }
    Ok([radius; 4])
}

/// The flat `{x1, y1, x2, y2, ...}` list (:483-487). Reads raw: a metatable could make the loop endless.
fn polygon_points(points: &Table) -> Result<(Vec<f64>, Vec<f64>)> {
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    let mut i: i64 = 1;
    loop {
        let vx: Value = points.raw_get(i)?;
        let vy: Value = points.raw_get(i + 1)?;
        if vx.is_nil() || vy.is_nil() {
            break;
        }
        xs.push(num(&vx, 0.0));
        ys.push(num(&vy, 0.0));
        i += 2;
    }
    Ok((xs, ys))
}

/// The pixels a paste reads: a texture's image, or a canvas's last upload.
fn source_image(source: &AnyUserData) -> Result<Option<Texture>> {
    if let Ok(canvas) = source.borrow::<LuaCanvas>() {
        return Ok(canvas.texture.image());
    }
    let texture = source.borrow::<LuaTexture>()?;
    Ok(texture.image())
}

fn paste_from(
    canvas: &LuaCanvas,
    source: Option<AnyUserData>,
    x: i64,
    y: i64,
    scale: f32,
    rotation: f32,
    anchor: &str,
) -> Result<()> {
    let Some(source) = source else { return Ok(()) };
    if let Some(image) = source_image(&source)? {
        canvas.paste(&image, x, y, scale, rotation, anchor);
    }
    Ok(())
}

fn is_true(options: &Table, key: &str) -> Result<bool> {
    Ok(matches!(field(options, key)?, Value::Boolean(true)))
}

impl AsTexture for LuaCanvas {
    fn texture(&self) -> &LuaTexture {
        &self.texture
    }
}

impl UserData for LuaCanvas {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        add_texture_fields(fields);
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        add_texture_methods(methods);

        methods.add_method(
            "SetPixel",
            |_, this, (x, y, r, g, b, a): (f64, f64, f64, f64, f64, f64)| {
                if let Some([x, y, r, g, b, a]) = ints([x, y, r, g, b, a]) {
                    this.state.borrow_mut().set_pixel(
                        i64::from(x),
                        i64::from(y),
                        rgba([r, g, b, a]),
                    );
                }
                Ok(())
            },
        );

        methods.add_method(
            "FillRect",
            |_, this, (x, y, w, h, r, g, b, a): (f64, f64, f64, f64, f64, f64, f64, f64)| {
                if let Some([x, y, w, h, r, g, b, a]) = ints([x, y, w, h, r, g, b, a]) {
                    this.state.borrow_mut().fill_rect(
                        i64::from(x),
                        i64::from(y),
                        i64::from(w),
                        i64::from(h),
                        rgba([r, g, b, a]),
                    );
                }
                Ok(())
            },
        );

        methods.add_method(
            "FillCircle",
            |_, this, (cx, cy, radius, r, g, b, a): (f64, f64, f64, f64, f64, f64, f64)| {
                if let Some([cx, cy, radius, r, g, b, a]) = ints([cx, cy, radius, r, g, b, a]) {
                    this.state.borrow_mut().fill_circle(
                        i64::from(cx),
                        i64::from(cy),
                        radius,
                        rgba([r, g, b, a]),
                    );
                }
                Ok(())
            },
        );

        methods.add_method(
            "StrokeLine",
            |_,
             this,
             (x0, y0, x1, y1, radius, r, g, b, a): (
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
            )| {
                if let Some([x0, y0, x1, y1, radius, r, g, b, a]) =
                    ints([x0, y0, x1, y1, radius, r, g, b, a])
                {
                    this.state
                        .borrow_mut()
                        .stroke_line(x0, y0, x1, y1, radius, rgba([r, g, b, a]));
                }
                Ok(())
            },
        );

        methods.add_method(
            "PasteTexture",
            |_, this, (source, x, y): (Option<AnyUserData>, f64, f64)| {
                if let Some([x, y]) = ints([x, y]) {
                    paste_from(
                        this,
                        source,
                        i64::from(x),
                        i64::from(y),
                        1.0,
                        0.0,
                        "topleft",
                    )?;
                }
                Ok(())
            },
        );

        methods.add_method(
            "PasteTextureTransformed",
            |_,
             this,
             (source, x, y, scale, rotation, anchor): (
                Option<AnyUserData>,
                f64,
                f64,
                f64,
                f64,
                Option<String>,
            )| {
                if let Some([x, y]) = ints([x, y]) {
                    let anchor = anchor.unwrap_or_default();
                    paste_from(
                        this,
                        source,
                        i64::from(x),
                        i64::from(y),
                        scale as f32,
                        rotation as f32,
                        &anchor,
                    )?;
                }
                Ok(())
            },
        );

        methods.add_method("Clear", |_, this, (r, g, b, a): (f64, f64, f64, f64)| {
            if let Some([r, g, b, a]) = ints([r, g, b, a]) {
                this.state.borrow_mut().clear(rgba([r, g, b, a]));
            }
            Ok(())
        });

        methods.add_method("CopyFrom", |_, this, other: Option<AnyUserData>| {
            if let Some(other) = other {
                let other = other.borrow::<LuaCanvas>()?;
                this.copy_from(&other);
            }
            Ok(())
        });

        methods.add_method("ClearTransparent", |_, this, ()| {
            this.state.borrow_mut().clear_transparent();
            Ok(())
        });

        methods.add_method("Upload", |_, this, options: Option<Table>| {
            let (extend_edges, release) = match &options {
                Some(options) => (
                    is_true(options, "extendEdges")?,
                    is_true(options, "release")?,
                ),
                None => (false, false),
            };
            this.upload_with(extend_edges, release);
            Ok(())
        });

        methods.add_method("ExtendEdges", |_, this, ()| {
            this.state.borrow_mut().extend_edges();
            Ok(())
        });

        // BlitPacked (:259-280): one packed 0xRRGGBB per pixel, row-major, 1-indexed; negative = cutout.
        methods.add_method(
            "BlitPacked",
            |_, this, (data, count): (Option<Table>, f64)| {
                let (Some(data), Some(count)) = (data, int(count)) else {
                    return Ok(());
                };
                this.state.borrow_mut().ensure_buf();
                let total = {
                    let pixels = this.state.borrow();
                    i64::from(count).min(pixels.w * pixels.h)
                };
                for i in 0..total {
                    // read the Lua value without holding the pixel borrow: a metamethod may call back in
                    let value: Value = data.get(i + 1)?;
                    let packed = match value {
                        Value::Integer(v) => v,
                        Value::Number(v) => v as i64,
                        _ => 0,
                    };
                    let colour = if packed < 0 {
                        [0, 0, 0, 0]
                    } else {
                        [(packed >> 16) as u8, (packed >> 8) as u8, packed as u8, 255]
                    };
                    let mut pixels = this.state.borrow_mut();
                    pixels.ensure_buf();
                    pixels.buf[i as usize] = colour;
                }
                {
                    let mut pixels = this.state.borrow_mut();
                    pixels.mark_all();
                }
                this.upload();
                Ok(())
            },
        );

        methods.add_method(
            "FillRoundRect",
            |_,
             this,
             (x, y, w, h, radius, r, g, b, a, options): (
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                Option<Table>,
            )| {
                if w <= 0.0 || h <= 0.0 {
                    return Ok(());
                }
                let Some(colour) = ints([r, g, b, a]) else {
                    return Ok(());
                };
                let style = style_of(raw_colour(colour), options.as_ref(), y, y + h)?;
                let corners = corner_radii(options.as_ref(), radius)?;
                this.state
                    .borrow_mut()
                    .fill_round_rect([x, y, w, h], corners, &style);
                Ok(())
            },
        );

        methods.add_method(
            "FillEllipse",
            |_,
             this,
             (x, y, w, h, r, g, b, a, options): (
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                Option<Table>,
            )| {
                if w <= 0.0 || h <= 0.0 {
                    return Ok(());
                }
                let Some(colour) = ints([r, g, b, a]) else {
                    return Ok(());
                };
                let style = style_of(raw_colour(colour), options.as_ref(), y, y + h)?;
                this.state.borrow_mut().fill_ellipse([x, y, w, h], &style);
                Ok(())
            },
        );

        type FillTriangleArgs = (
            f64,
            f64,
            f64,
            f64,
            f64,
            f64,
            f64,
            f64,
            f64,
            f64,
            Option<Table>,
        );
        methods.add_method(
            "FillTriangle",
            |_, this, (x1, y1, x2, y2, x3, y3, r, g, b, a, options): FillTriangleArgs| {
                let Some(colour) = ints([r, g, b, a]) else {
                    return Ok(());
                };
                let top = y1.min(y2).min(y3);
                let bottom = y1.max(y2).max(y3);
                let style = style_of(raw_colour(colour), options.as_ref(), top, bottom)?;
                this.state
                    .borrow_mut()
                    .fill_triangle([[x1, y1], [x2, y2], [x3, y3]], &style);
                Ok(())
            },
        );

        methods.add_method(
            "FillCapsule",
            |_,
             this,
             (x0, y0, x1, y1, radius, r, g, b, a, options): (
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                Option<Table>,
            )| {
                if radius <= 0.0 {
                    return Ok(());
                }
                let Some(colour) = ints([r, g, b, a]) else {
                    return Ok(());
                };
                let top = y0.min(y1) - radius;
                let bottom = y0.max(y1) + radius;
                let style = style_of(raw_colour(colour), options.as_ref(), top, bottom)?;
                this.state
                    .borrow_mut()
                    .fill_capsule([x0, y0, x1, y1], radius, &style);
                Ok(())
            },
        );

        methods.add_method(
            "FillPolygon",
            |_, this, (points, r, g, b, a, options): (Option<Table>, f64, f64, f64, f64, Option<Table>)| {
                let Some(points) = points else { return Ok(()) };
                let (xs, ys) = polygon_points(&points)?;
                let Some(colour) = ints([r, g, b, a]) else { return Ok(()) };
                if xs.len() < 3 {
                    return Ok(());
                }
                let min_y = ys.iter().copied().fold(f64::INFINITY, f64::min);
                let max_y = ys.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let style = style_of(raw_colour(colour), options.as_ref(), min_y, max_y)?;
                this.state.borrow_mut().fill_polygon(&xs, &ys, &style);
                Ok(())
            },
        );
    }
}

/// Installs the `CANVAS` global: `CANVAS:CreateCanvas(width, height)` (:580-585).
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    table.set(
        "CreateCanvas",
        lua.create_function(move |lua, (_this, width, height): (Value, f64, f64)| {
            // a non-integer size is an invalid argument: no canvas (nil), as the other no-op calls
            let (Some(width), Some(height)) = (int(width), int(height)) else {
                return Ok(Value::Nil);
            };
            let canvas =
                LuaCanvas::new(c.world(), i64::from(width.max(1)), i64::from(height.max(1)))?;
            Ok(Value::UserData(lua.create_userdata(canvas)?))
        })?,
    )?;

    lua.globals().set("CANVAS", table)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(mode: Mode) -> Style {
        Style {
            mode,
            soft: 1.0,
            top: [255.0, 0.0, 0.0, 255.0],
            bottom: [255.0, 0.0, 0.0, 255.0],
            gradient: false,
            from_y: 0.0,
            to_y: 1.0,
        }
    }

    fn pixels(w: i64, h: i64, buf: Vec<Rgba>) -> Pixels {
        Pixels {
            w,
            h,
            buf,
            dirty: None,
            released: false,
        }
    }

    #[test]
    fn edge_coverage_is_half_and_soft_edges_are_smoothstep() {
        // LuaCanvas.cs:329-333 with soft <= 1: clamp(0.5 - d).
        assert_eq!(coverage(0.0, 1.0), 0.5);
        assert_eq!(coverage(-0.5, 1.0), 1.0);
        assert_eq!(coverage(0.5, 1.0), 0.0);
        // soft = 2: t = clamp(0.5 - d / 2), then 3t^2 - 2t^3. At d = 0, t = 0.5 -> 0.5.
        assert_eq!(coverage(0.0, 2.0), 0.5);
        // d = 0.5 gives t = 0.25 -> 3/16 - 2/64 = 0.15625.
        assert!((coverage(0.5, 2.0) - 0.15625).abs() < 1e-12);
    }

    #[test]
    fn over_blend_at_half_coverage_rounds_colour_ties_to_even() {
        // Red at alpha 255 covering half of an opaque blue pixel (:353-365):
        // sa = 0.5, k = 0.5, oa = 1, r = 255*0.5 = 127.5 -> 128 (ties to even), b = 127.5 -> 128.
        let mut p = pixels(1, 1, vec![[0, 0, 255, 255]]);
        p.blend_pixel(0, [255.0, 0.0, 0.0, 255.0], 0.5, Mode::Over);
        assert_eq!(p.buf[0], [128, 0, 128, 255]);
    }

    #[test]
    fn over_blend_of_alpha_128_red_on_blue() {
        // sa = 128/255, k = 1 - sa, oa = 1: r = 255*sa = 128, b = 255*k = 127 (both after rounding).
        let mut p = pixels(1, 1, vec![[0, 0, 255, 255]]);
        p.blend_pixel(0, [255.0, 0.0, 0.0, 128.0], 1.0, Mode::Over);
        assert_eq!(p.buf[0], [128, 0, 127, 255]);
    }

    #[test]
    fn cut_at_half_coverage_halves_the_alpha_with_ties_to_even() {
        // alpha = round(clamp(da * (1 - sa)) * 255) with sa = 0.5 -> round(127.5) = 128 (:341).
        let mut p = pixels(1, 1, vec![[255, 0, 0, 255]]);
        p.blend_pixel(0, [0.0, 0.0, 0.0, 255.0], 0.5, Mode::Cut);
        assert_eq!(p.buf[0], [255, 0, 0, 128]);
    }

    #[test]
    fn replace_keeps_the_shapes_colour_and_coverage_weights_the_swap() {
        // Replace at full cover with alpha 128: the colour is the shape's, the alpha is 128 (:347-352).
        let mut p = pixels(1, 1, vec![[0, 0, 255, 255]]);
        p.blend_pixel(0, [255.0, 0.0, 0.0, 128.0], 1.0, Mode::Replace);
        assert_eq!(p.buf[0], [255, 0, 0, 128]);
    }

    #[test]
    fn extend_edges_weights_each_neighbour_by_its_alpha() {
        // 3x1: left (200,0,0,255), middle transparent, right (0,0,100,128).
        // Middle colour = (200*255 + 0*128)/383 = 133.16 -> 133; blue = (0 + 100*128)/383 = 33.42 -> 33.
        let mut p = pixels(3, 1, vec![[200, 0, 0, 255], [0, 0, 0, 0], [0, 0, 100, 128]]);
        p.extend_edges();
        assert_eq!(p.buf[1], [133, 0, 33, 0]);
        assert_eq!(p.buf[0], [200, 0, 0, 255]);
    }

    #[test]
    fn gradient_interpolates_between_the_two_ends_by_row() {
        let mut st = style(Mode::Over);
        st.gradient = true;
        st.top = [0.0, 0.0, 0.0, 255.0];
        st.bottom = [255.0, 255.0, 255.0, 255.0];
        st.from_y = 0.0;
        st.to_y = 10.0;
        assert_eq!(row_colour(&st, 5.0)[0], 127.5);
        assert_eq!(row_colour(&st, 20.0)[0], 255.0, "clamped below the span");
        st.to_y = 0.0;
        assert_eq!(
            row_colour(&st, 5.0)[0],
            0.0,
            "an empty span draws the top colour"
        );
    }

    #[test]
    fn the_dirty_rectangle_grows_to_cover_every_write() {
        let mut p = pixels(4, 4, vec![[0; 4]; 16]);
        p.mark_dirty(1, 1, 1, 1);
        p.mark_dirty(3, 0, 3, 0);
        assert_eq!(p.dirty, Some((1, 0, 3, 1)));
    }
}
