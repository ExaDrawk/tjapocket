//! Straight ARGB frame words to Android's little-endian RGBA bitmap storage.

#[inline(always)]
fn swap_red_blue(pixel: u32) -> u32 {
    (pixel & 0xFF00_FF00) | ((pixel & 0xFF) << 16) | ((pixel >> 16) & 0xFF)
}

#[cfg(target_arch = "aarch64")]
#[inline]
pub(crate) fn convert_argb_slice(pixels: &mut [u32], premultiply: bool) {
    use std::arch::aarch64::*;
    // For every 8-bit channel/alpha pair, (product + 128 +
    // ((product + 128) >> 8)) >> 8 equals (product + 127) / 255.
    // Products plus rounding fit u16, including opaque white (65407).
    #[inline(always)]
    unsafe fn multiply(channel: uint8x16_t, alpha: uint8x16_t) -> uint8x16_t {
        unsafe {
            let low=vaddq_u16(vmull_u8(vget_low_u8(channel),vget_low_u8(alpha)),vdupq_n_u16(128));
            let high=vaddq_u16(vmull_u8(vget_high_u8(channel),vget_high_u8(alpha)),vdupq_n_u16(128));
            vcombine_u8(vshrn_n_u16::<8>(vaddq_u16(low,vshrq_n_u16::<8>(low))),
                vshrn_n_u16::<8>(vaddq_u16(high,vshrq_n_u16::<8>(high))))
        }
    }
    const SWAP:[u8;16]=[2,1,0,3,6,5,4,7,10,9,8,11,14,13,12,15];
    let indices=unsafe {vld1q_u8(SWAP.as_ptr())};
    let mut offset=0;
    while offset+4<=pixels.len() {
        unsafe {
            let words=vld1q_u32(pixels.as_ptr().add(offset));
            if vmaxvq_u32(words)==0 {offset+=4;continue;}
            let alpha=vshrq_n_u32::<24>(words);
            if !premultiply || vminvq_u32(alpha)==255 {
                vst1q_u8(pixels.as_mut_ptr().add(offset).cast(),vqtbl1q_u8(vreinterpretq_u8_u32(words),indices));
            } else {
                let opaque=vceqq_u32(alpha,vdupq_n_u32(255));
                if vminvq_u32(vorrq_u32(opaque,vceqq_u32(alpha,vdupq_n_u32(0))))==u32::MAX {
                    vst1q_u8(pixels.as_mut_ptr().add(offset).cast(),vqtbl1q_u8(vreinterpretq_u8_u32(vandq_u32(words,opaque)),indices));
                } else if offset+16<=pixels.len() {
                    // Keep the existing sparse/opaque fast paths. Only a block
                    // with partial alpha pays for the 16-pixel deinterleave.
                    // Unaligned loads/stores are supported; bounds cover 64 bytes.
                    let c=vld4q_u8(pixels.as_ptr().add(offset).cast()); // B,G,R,A
                    vst4q_u8(pixels.as_mut_ptr().add(offset).cast(),uint8x16x4_t(
                        multiply(c.2,c.3),multiply(c.1,c.3),multiply(c.0,c.3),c.3));
                    offset+=16;continue;
                } else {
                    for p in &mut pixels[offset..offset+4] {*p=swap_red_blue(tja_render::premultiply_argb(*p));}
                }
            }
        }
        offset+=4;
    }
    for pixel in &mut pixels[offset..] {
        *pixel=swap_red_blue(if premultiply {tja_render::premultiply_argb(*pixel)} else {*pixel});
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[inline]
pub(crate) fn convert_argb_slice(pixels: &mut [u32], premultiply: bool) {
    for pixel in pixels {
        *pixel=swap_red_blue(if premultiply {tja_render::premultiply_argb(*pixel)} else {*pixel});
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn oracle(pixel:u32,premultiply:bool)->u32 {
        let a= pixel>>24;
        let channel=|shift:u32| {let v=(pixel>>shift)&255u32; if premultiply {(v*a+127)/255} else {v}};
        a<<24|channel(0)<<16|channel(8)<<8|channel(16)
    }
    #[test]
    fn all_channel_alpha_pairs_match_independent_integer_reference() {
        let input=(0..256u32).flat_map(|a|(0..256u32).map(move |v|a<<24|v<<16|(255-v)<<8|((v*73+19)&255))).collect::<Vec<_>>();
        for premultiply in [false,true] {
            let mut actual=input.clone();convert_argb_slice(&mut actual,premultiply);
            for (&actual,&input) in actual.iter().zip(&input) {assert_eq!(actual,oracle(input,premultiply));}
        }
    }
    #[test]
    fn tails_unaligned_slices_and_hidden_transparent_colors_are_preserved_correctly() {
        for offset in 0..16 {
            for len in 0..66 {
                for premultiply in [false,true] {
                    let mut actual=(0..100u32).map(|i|i.wrapping_mul(0x1973A59B)).collect::<Vec<_>>();
                    actual[20]=0x00123456;
                    let mut expected=actual.clone();
                    for p in &mut expected[offset..offset+len] {*p=oracle(*p,premultiply);}
                    convert_argb_slice(&mut actual[offset..offset+len],premultiply);
                    assert_eq!(actual,expected,"offset={offset} len={len} premultiply={premultiply}");
                }
            }
        }
    }
}
