//! YUV 4:2:0 to RGBA8 for the decoded pictures.
//!
//! The conversion applies the VUI matrix with full or limited range and round-to-nearest, but
//! is computed from per-value tables in 16.16 fixed point, so a pixel costs three table reads and three adds. Each R, G, B
//! is `Y + A(Cr) + B(Cb)` (the matrix is linear), so the tables hold the chroma terms. The rows are split into bands over
//! scoped threads, and the caller's buffer receives the output (no allocation per pixel).
//!
//! Where the exact value lies within 2^-16 of a rounding boundary the fixed point may round the
//! other way; the tests measure the largest difference against the scalar reference.
//!
//! Only 4:2:0 pictures with even width and height (every H.264 4:2:0 frame has an even crop origin)
//! and the supported matrices are converted; the rest return an error.

use crate::color::VideoColor;

const ONE: f64 = 65536.0;

/// The value tables of one colour description: `R = y + ar[cr] + br[cb]`, likewise for G and B.
struct Tables {
    y: [i32; 256],
    ar: [i32; 256],
    br: [i32; 256],
    ag: [i32; 256],
    bg: [i32; 256],
    ab: [i32; 256],
    bb: [i32; 256],
}

/// Annex E, table E-3: the normalized Y row of the RGB-to-XYZ matrix.
fn primaries_kr_kb(primaries: u8) -> Option<(f64, f64)> {
    match primaries {
        1 => Some((0.2126, 0.0722)),
        5 => Some((0.22200431, 0.07134092)),
        6 | 7 => Some((0.21237636, 0.08656378)),
        9 => Some((0.2627, 0.0593)),
        12 => Some((0.22897456, 0.07928691)),
        _ => None,
    }
}

fn tables(color: &VideoColor) -> Option<Tables> {
    // The coefficients for each matrix; 8 (YCgCo) and the constant-luminance codes are separate.
    let (kr, kb) = match color.matrix_coefficients {
        1 => (0.2126, 0.0722),
        2 | 5 | 6 => (0.299, 0.114),
        4 => (0.30, 0.11),
        7 => (0.212, 0.087),
        9 => (0.2627, 0.0593),
        12 => primaries_kr_kb(color.primaries)?,
        8 => return Some(ycgco_tables(color)),
        _ => return None,
    };
    let (y_offset, y_scale, c_scale) = if color.full_range {
        (0.0, 1.0, 1.0)
    } else {
        (16.0, 255.0 / 219.0, 255.0 / 224.0)
    };
    let kg = 1.0 - kr - kb;
    let mut t = empty_tables();
    for v in 0..256 {
        let y = (v as f64 - y_offset) * y_scale;
        t.y[v] = (y * ONE).round() as i32;
        let c = (v as f64 - 128.0) * c_scale;
        // r = y + (2 - 2kr) cr, b = y + (2 - 2kb) cb, g = y + (-kr (2 - 2kr) cr - kb (2 - 2kb) cb) / kg
        let a = (2.0 - 2.0 * kr) * c;
        let b = (2.0 - 2.0 * kb) * c;
        t.ar[v] = (a * ONE).round() as i32;
        t.bb[v] = (b * ONE).round() as i32;
        t.ag[v] = (-kr * a / kg * ONE).round() as i32;
        t.bg[v] = (-kb * b / kg * ONE).round() as i32;
    }
    Some(t)
}

/// `to_rgba`'s matrix 8: r = y - cb + cr, g = y + cb, b = y - cb - cr.
fn ycgco_tables(color: &VideoColor) -> Tables {
    let (y_offset, y_scale, c_scale) = if color.full_range {
        (0.0, 1.0, 1.0)
    } else {
        (16.0, 255.0 / 219.0, 255.0 / 224.0)
    };
    let mut t = empty_tables();
    for v in 0..256 {
        let y = (v as f64 - y_offset) * y_scale;
        t.y[v] = (y * ONE).round() as i32;
        let c = (v as f64 - 128.0) * c_scale;
        t.ar[v] = (c * ONE).round() as i32; // + cr in R
        t.br[v] = (-c * ONE).round() as i32; // - cb in R (indexed by cb below)
        t.ag[v] = 0;
        t.bg[v] = (c * ONE).round() as i32; // + cb in G
        t.ab[v] = (-c * ONE).round() as i32; // - cr in B
        t.bb[v] = (-c * ONE).round() as i32; // - cb in B
    }
    // R's cb term and B's cr term use the same chroma value tables as above, indexed by their own sample.
    t
}

fn empty_tables() -> Tables {
    Tables {
        y: [0; 256],
        ar: [0; 256],
        br: [0; 256],
        ag: [0; 256],
        bg: [0; 256],
        ab: [0; 256],
        bb: [0; 256],
    }
}

#[inline(always)]
fn clamp8(v: i32) -> u8 {
    ((v + 32768) >> 16).clamp(0, 255) as u8
}

/// One display row pair's worth of output rows: `ys` the luma rows, `cbs`/`crs` the chroma rows (one per two rows).
/// The portable reference: every architecture's result must match it byte for byte.
// Only the tests call it directly on aarch64; NEON handles the rows in normal builds.
#[cfg_attr(target_arch = "aarch64", allow(dead_code))]
fn convert_band_scalar(
    ys: &[&[u8]],
    cbs: &[&[u8]],
    crs: &[&[u8]],
    first_row: usize,
    out: &mut [u8],
    width: usize,
    t: &Tables,
) {
    for (i, dst) in out.chunks_exact_mut(width * 4).enumerate() {
        let row = first_row + i;
        let y_row = ys[row];
        let cb_row = cbs[row / 2];
        let cr_row = crs[row / 2];
        for (x, px) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let cb = cb_row[x / 2] as usize;
            let cr = cr_row[x / 2] as usize;
            let yq = t.y[y_row[x] as usize];
            px[0] = clamp8(yq + t.ar[cr] + t.br[cb]);
            px[1] = clamp8(yq + t.ag[cr] + t.bg[cb]);
            px[2] = clamp8(yq + t.ab[cr] + t.bb[cb]);
            px[3] = 255;
        }
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
fn convert_band(
    ys: &[&[u8]],
    cbs: &[&[u8]],
    crs: &[&[u8]],
    first_row: usize,
    out: &mut [u8],
    width: usize,
    t: &Tables,
) {
    neon::convert_band(ys, cbs, crs, first_row, out, width, t);
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
fn convert_band(
    ys: &[&[u8]],
    cbs: &[&[u8]],
    crs: &[&[u8]],
    first_row: usize,
    out: &mut [u8],
    width: usize,
    t: &Tables,
) {
    convert_band_scalar(ys, cbs, crs, first_row, out, width, t);
}

/// NEON: the same fixed-point arithmetic in i32 vectors, eight pixels at a time.
///
/// The chroma terms are shared by each pixel pair, so they are summed once per pair
/// (`ar[cr] + br[cb]`, ...); only the luma table read stays per pixel. `clamp8` is
/// reproduced exactly: `(v + 32768) >> 16`, then clamp to 0..=255.
#[cfg(target_arch = "aarch64")]
mod neon {
    use super::{clamp8, Tables};
    use std::arch::aarch64::*;

    #[inline(always)]
    unsafe fn clamp8x4(v: int32x4_t) -> int16x4_t {
        let shifted = vshrq_n_s32::<16>(vaddq_s32(v, vdupq_n_s32(32768)));
        let clamped = vminq_s32(vmaxq_s32(shifted, vdupq_n_s32(0)), vdupq_n_s32(255));
        vmovn_s32(clamped)
    }

    /// Even and odd lanes (pixels 2k and 2k+1) to their in-order bytes.
    #[inline(always)]
    unsafe fn interleave(even: int16x4_t, odd: int16x4_t) -> uint8x8_t {
        vreinterpret_u8_s8(vmovn_s16(vcombine_s16(
            vzip1_s16(even, odd),
            vzip2_s16(even, odd),
        )))
    }

    pub(super) fn convert_band(
        ys: &[&[u8]],
        cbs: &[&[u8]],
        crs: &[&[u8]],
        first_row: usize,
        out: &mut [u8],
        width: usize,
        t: &Tables,
    ) {
        let pairs = width / 2;
        for (i, row_out) in out.chunks_exact_mut(width * 4).enumerate() {
            let row = first_row + i;
            let y_row = ys[row];
            let cb_row = cbs[row / 2];
            let cr_row = crs[row / 2];
            // The scalar path indexes these directly and panics when a row is short;
            // an assert keeps the unchecked reads below equivalent.
            assert!(
                y_row.len() >= width
                    && cb_row.len() >= (width + 1) / 2
                    && cr_row.len() >= (width + 1) / 2
            );
            unsafe {
                let yp = y_row.as_ptr();
                let cbp = cb_row.as_ptr();
                let crp = cr_row.as_ptr();
                let mut dp = row_out.as_mut_ptr();
                let mut p = 0usize;
                while p + 4 <= pairs {
                    let (mut ye, mut yo) = ([0i32; 4], [0i32; 4]);
                    let (mut vr, mut vg, mut vb) = ([0i32; 4], [0i32; 4], [0i32; 4]);
                    for k in 0..4 {
                        let cb = *cbp.add(p + k) as usize;
                        let cr = *crp.add(p + k) as usize;
                        vr[k] = t.ar[cr] + t.br[cb];
                        vg[k] = t.ag[cr] + t.bg[cb];
                        vb[k] = t.ab[cr] + t.bb[cb];
                        ye[k] = *t.y.get_unchecked(*yp.add(2 * (p + k)) as usize);
                        yo[k] = *t.y.get_unchecked(*yp.add(2 * (p + k) + 1) as usize);
                    }
                    let ve = vld1q_s32(ye.as_ptr());
                    let vo = vld1q_s32(yo.as_ptr());
                    let r = vld1q_s32(vr.as_ptr());
                    let g = vld1q_s32(vg.as_ptr());
                    let b = vld1q_s32(vb.as_ptr());
                    let r8 = interleave(clamp8x4(vaddq_s32(ve, r)), clamp8x4(vaddq_s32(vo, r)));
                    let g8 = interleave(clamp8x4(vaddq_s32(ve, g)), clamp8x4(vaddq_s32(vo, g)));
                    let b8 = interleave(clamp8x4(vaddq_s32(ve, b)), clamp8x4(vaddq_s32(vo, b)));
                    let a8 = vdup_n_u8(255);
                    // RGBA: R/G interleaved, B/A interleaved, then the two pairs zipped.
                    let rg_lo = vreinterpret_u16_u8(vzip1_u8(r8, g8));
                    let rg_hi = vreinterpret_u16_u8(vzip2_u8(r8, g8));
                    let ba_lo = vreinterpret_u16_u8(vzip1_u8(b8, a8));
                    let ba_hi = vreinterpret_u16_u8(vzip2_u8(b8, a8));
                    let first = vcombine_u8(
                        vreinterpret_u8_u16(vzip1_u16(rg_lo, ba_lo)),
                        vreinterpret_u8_u16(vzip2_u16(rg_lo, ba_lo)),
                    );
                    let second = vcombine_u8(
                        vreinterpret_u8_u16(vzip1_u16(rg_hi, ba_hi)),
                        vreinterpret_u8_u16(vzip2_u16(rg_hi, ba_hi)),
                    );
                    vst1q_u8(dp, first);
                    vst1q_u8(dp.add(16), second);
                    dp = dp.add(32);
                    p += 4;
                }
                // Tail (a width not a multiple of 8, or an odd last pixel): the scalar formula.
                for x in 2 * p..width {
                    let cb = *cbp.add(x / 2) as usize;
                    let cr = *crp.add(x / 2) as usize;
                    let yq = t.y[*yp.add(x) as usize];
                    let px = dp;
                    *px = clamp8(yq + t.ar[cr] + t.br[cb]);
                    *px.add(1) = clamp8(yq + t.ag[cr] + t.bg[cb]);
                    *px.add(2) = clamp8(yq + t.ab[cr] + t.bb[cb]);
                    *px.add(3) = 255;
                    dp = dp.add(4);
                }
            }
        }
    }
}

/// The conversion for any planar 4:2:0 picture given as its rows (the MediaCodec output arrives
/// here after the stride and crop handling in [`crate::picture`]).
// Only the Android MediaCodec path and the tests call this; on other builds it is unused.
#[cfg_attr(not(all(target_os = "android", feature = "media")), allow(dead_code))]
pub(crate) fn convert_rows_into(
    width: usize,
    height: usize,
    ys: &[&[u8]],
    cbs: &[&[u8]],
    crs: &[&[u8]],
    color: &VideoColor,
    out: &mut [u8],
) -> Result<(), &'static str> {
    if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err("odd picture size");
    }
    if out.len() != width * height * 4 {
        return Err("output size");
    }
    let t = tables(color).ok_or("VUI matrix for RGBA")?;
    if ys.len() != height || cbs.len() != height / 2 || crs.len() != height / 2 {
        return Err("plane rows");
    }
    // 復号・変換に使うスレッドは最大 3 本（h264 側の決定）。演奏の 120 Hz 描画と音声に
    // コアを残すため、端末のコア数が多くても増やさない。
    let threads = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 3);
    // Bands of whole row pairs, so a band never splits a chroma row between two threads.
    let pairs = height / 2;
    let pairs_per_band = pairs.div_ceil(threads).max(1);
    let rows_per_band = pairs_per_band * 2;
    if threads == 1 || height < 4 {
        convert_band(ys, cbs, crs, 0, out, width, &t);
        return Ok(());
    }
    std::thread::scope(|scope| {
        for (band, chunk) in out.chunks_mut(rows_per_band * width * 4).enumerate() {
            let (ys, cbs, crs, t) = (ys, cbs, crs, &t);
            scope.spawn(move || convert_band(ys, cbs, crs, band * rows_per_band, chunk, width, t));
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic bytes, so a failing size can be reproduced.
    fn fill(seed: u32, data: &mut [u8]) {
        let mut state = seed;
        for v in data.iter_mut() {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            *v = (state >> 24) as u8;
        }
    }

    #[cfg(target_arch = "aarch64")]
    fn colors() -> Vec<VideoColor> {
        let mut colors = Vec::new();
        for full_range in [false, true] {
            for matrix_coefficients in [1u8, 2, 4, 5, 6, 7, 8, 9, 12] {
                colors.push(VideoColor {
                    full_range,
                    primaries: 1,
                    transfer_characteristics: 1,
                    matrix_coefficients,
                });
            }
        }
        // Matrix 12 takes its coefficients from the primaries.
        colors.push(VideoColor {
            full_range: false,
            primaries: 9,
            transfer_characteristics: 1,
            matrix_coefficients: 12,
        });
        colors
    }

    struct Rows {
        data: Vec<Vec<u8>>,
    }

    impl Rows {
        /// `planes` rows of `width` bytes, each at `offset` in a `stride`-long buffer: a crop
        /// origin and row padding like a decoder's image.
        fn new(
            planes: usize,
            rows: usize,
            width: usize,
            offset: usize,
            stride: usize,
            seed: u32,
        ) -> Rows {
            let mut data = Vec::new();
            for plane in 0..planes {
                let mut buffers = Vec::new();
                for row in 0..rows {
                    let mut buffer = vec![0u8; offset + stride + width];
                    fill(seed ^ ((plane * 131 + row) as u32), &mut buffer);
                    buffers.push(buffer);
                }
                data.extend(buffers);
            }
            Rows { data }
        }
    }

    /// Runs one band through `f` with rows cut at `offset` (the crop) and `width` long.
    #[cfg(target_arch = "aarch64")]
    fn run(
        f: impl Fn(&[&[u8]], &[&[u8]], &[&[u8]], usize, &mut [u8], usize, &Tables),
        rows: &Rows,
        ys: usize,
        cs: usize,
        width: usize,
        height: usize,
        offset: usize,
        color: &VideoColor,
    ) -> Vec<u8> {
        let y: Vec<&[u8]> = (0..ys)
            .map(|i| &rows.data[i][offset..offset + width])
            .collect();
        let cb: Vec<&[u8]> = (0..cs)
            .map(|i| &rows.data[ys + i][offset..offset + width / 2 + 1])
            .collect();
        let cr: Vec<&[u8]> = (0..cs)
            .map(|i| &rows.data[2 * ys + i][offset..offset + width / 2 + 1])
            .collect();
        let mut out = vec![0u8; width * height * 4];
        let t = tables(color).expect("a matrix");
        f(&y, &cb, &cr, 0, &mut out, width, &t);
        out
    }

    #[cfg(target_arch = "aarch64")]
    #[test]
    fn the_neon_band_matches_the_scalar_band_byte_for_byte() {
        let widths = [
            2usize, 3, 4, 5, 7, 8, 9, 10, 15, 16, 17, 18, 31, 32, 33, 64, 127,
        ];
        let heights = [2usize, 3, 4, 5, 6, 8];
        for &width in &widths {
            for &height in &heights {
                for &offset in &[0usize, 3] {
                    for color in colors() {
                        let chroma_rows = (height + 1) / 2;
                        let rows = Rows::new(
                            3,
                            height,
                            width / 2 + 1,
                            offset,
                            width + 5,
                            (width * 131 + height * 17 + offset) as u32,
                        );
                        let scalar = run(
                            convert_band_scalar,
                            &rows,
                            height,
                            chroma_rows,
                            width,
                            height,
                            offset,
                            &color,
                        );
                        let neon = run(
                            convert_band,
                            &rows,
                            height,
                            chroma_rows,
                            width,
                            height,
                            offset,
                            &color,
                        );
                        assert_eq!(
                            scalar, neon,
                            "width={width} height={height} offset={offset} matrix={}",
                            color.matrix_coefficients
                        );
                    }
                }
            }
        }
    }

    /// The row bands and threads must not change a byte (runs on every architecture).
    #[test]
    fn the_threaded_conversion_matches_the_scalar_band() {
        let (width, height) = (68usize, 14);
        let rows = Rows::new(3, height, width, 0, width + 2, 7);
        let y: Vec<&[u8]> = (0..height).map(|i| &rows.data[i][..width]).collect();
        let cb: Vec<&[u8]> = (0..height / 2)
            .map(|i| &rows.data[height + i][..width / 2 + 1])
            .collect();
        let cr: Vec<&[u8]> = (0..height / 2)
            .map(|i| &rows.data[2 * height + i][..width / 2 + 1])
            .collect();
        let mut expected = vec![0u8; width * height * 4];
        let t = tables(&VideoColor::default()).expect("a matrix");
        convert_band_scalar(&y, &cb, &cr, 0, &mut expected, width, &t);
        let mut got = vec![0u8; width * height * 4];
        convert_rows_into(
            width,
            height,
            &y,
            &cb,
            &cr,
            &VideoColor::default(),
            &mut got,
        )
        .expect("converts");
        assert_eq!(expected, got);
    }

    #[test]
    fn odd_sizes_are_refused() {
        let rows = Rows::new(3, 4, 5, 0, 5, 1);
        let y: Vec<&[u8]> = (0..4).map(|i| &rows.data[i][..5]).collect();
        let cb: Vec<&[u8]> = (0..2).map(|i| &rows.data[4 + i][..3]).collect();
        let cr: Vec<&[u8]> = (0..2).map(|i| &rows.data[6 + i][..3]).collect();
        let mut out = vec![0u8; 5 * 4 * 4];
        assert!(convert_rows_into(5, 4, &y, &cb, &cr, &VideoColor::default(), &mut out).is_err());
        assert!(convert_rows_into(4, 5, &y, &cb, &cr, &VideoColor::default(), &mut out).is_err());
    }

    /// Device timing of one 1080p band, scalar against NEON (run under `taskset` for a core).
    /// Not an assertion: the numbers are read from the printed line.
    #[cfg(target_arch = "aarch64")]
    #[test]
    fn the_1080p_band_time_scalar_against_neon() {
        use std::time::Instant;
        let (width, height) = (1920usize, 1080);
        let rows = Rows::new(3, height, width, 0, width, 11);
        let y: Vec<&[u8]> = (0..height).map(|i| &rows.data[i][..width]).collect();
        let cb: Vec<&[u8]> = (0..height / 2)
            .map(|i| &rows.data[height + i][..width / 2])
            .collect();
        let cr: Vec<&[u8]> = (0..height / 2)
            .map(|i| &rows.data[2 * height + i][..width / 2])
            .collect();
        let color = VideoColor::default();
        let t = tables(&color).expect("a matrix");
        let mut out = vec![0u8; width * height * 4];
        let frames = 30;
        for (name, f) in [
            (
                "scalar",
                convert_band_scalar
                    as fn(&[&[u8]], &[&[u8]], &[&[u8]], usize, &mut [u8], usize, &Tables),
            ),
            (
                "neon",
                convert_band as fn(&[&[u8]], &[&[u8]], &[&[u8]], usize, &mut [u8], usize, &Tables),
            ),
        ] {
            let started = Instant::now();
            for _ in 0..frames {
                f(&y, &cb, &cr, 0, &mut out, width, &t);
            }
            println!(
                "band_1080p_{name}_ms={:.2}",
                started.elapsed().as_secs_f64() * 1000.0 / frames as f64
            );
        }
    }
}
