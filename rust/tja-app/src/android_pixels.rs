//! Premultiplied Frame words to Android's little-endian RGBA bitmap storage.
//!
//! `Frame` pixels are already premultiplied (`tja_render::Frame`), so a
//! premultiplied destination only swaps red and blue. A straight-alpha
//! destination takes the inverse conversion.

#[inline(always)]
fn swap_red_blue(pixel: u32) -> u32 {
    (pixel & 0xFF00_FF00) | ((pixel & 0xFF) << 16) | ((pixel >> 16) & 0xFF)
}

/// Java `int[]` targets (`Bitmap.setPixels`) take straight-alpha ARGB.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn straight_words(pixels: &mut [u32]) {
    for pixel in pixels {
        *pixel = tja_render::straight_argb(*pixel);
    }
}

#[cfg(target_arch = "aarch64")]
#[inline]
pub(crate) fn convert_argb_slice(pixels: &mut [u32], premultiply: bool) {
    use std::arch::aarch64::*;
    if !premultiply {
        for pixel in pixels {
            *pixel = swap_red_blue(tja_render::straight_argb(*pixel));
        }
        return;
    }
    const SWAP: [u8; 16] = [2, 1, 0, 3, 6, 5, 4, 7, 10, 9, 8, 11, 14, 13, 12, 15];
    let mut offset = 0;
    unsafe {
        let indices = vld1q_u8(SWAP.as_ptr());
        while offset + 4 <= pixels.len() {
            let words = vld1q_u32(pixels.as_ptr().add(offset));
            vst1q_u8(
                pixels.as_mut_ptr().add(offset).cast(),
                vqtbl1q_u8(vreinterpretq_u8_u32(words), indices),
            );
            offset += 4;
        }
    }
    for pixel in &mut pixels[offset..] {
        *pixel = swap_red_blue(*pixel);
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
pub(crate) fn convert_argb_slice(pixels: &mut [u32], premultiply: bool) {
    for pixel in pixels {
        let straight = if premultiply {
            *pixel
        } else {
            tja_render::straight_argb(*pixel)
        };
        *pixel = swap_red_blue(straight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Independent integer reference for the two destination kinds.
    fn reference_pixel(pixel: u32, premultiply: bool) -> u32 {
        let a = pixel >> 24;
        let channel = |shift: u32| {
            let v = (pixel >> shift) & 255u32;
            if premultiply || a == 255 {
                v
            } else if a == 0 {
                0
            } else {
                ((v * 255 + a / 2).checked_div(a).unwrap_or(255)).min(255)
            }
        };
        a << 24 | channel(0) << 16 | channel(8) << 8 | channel(16)
    }

    #[test]
    fn all_channel_alpha_pairs_match_independent_integer_reference() {
        let input = (0..256u32)
            .flat_map(|a| {
                (0..256u32).map(move |v| a << 24 | v << 16 | (255 - v) << 8 | ((v * 73 + 19) & 255))
            })
            .collect::<Vec<_>>();
        for premultiply in [false, true] {
            let mut actual = input.clone();
            convert_argb_slice(&mut actual, premultiply);
            for (&actual, &input) in actual.iter().zip(&input) {
                assert_eq!(actual, reference_pixel(input, premultiply));
            }
        }
    }

    #[test]
    fn tails_unaligned_slices_and_additive_transparent_colors_are_preserved() {
        for offset in 0..16 {
            for len in 0..66 {
                for premultiply in [false, true] {
                    let mut actual = (0..100u32)
                        .map(|i| i.wrapping_mul(0x1973_A59B))
                        .collect::<Vec<_>>();
                    // A transparent pixel with colour is additive light on a premultiplied layer.
                    actual[20] = 0x0012_3456;
                    let mut expected = actual.clone();
                    for p in &mut expected[offset..offset + len] {
                        *p = reference_pixel(*p, premultiply);
                    }
                    convert_argb_slice(&mut actual[offset..offset + len], premultiply);
                    assert_eq!(
                        actual, expected,
                        "offset={offset} len={len} premultiply={premultiply}"
                    );
                }
            }
        }
    }
}
