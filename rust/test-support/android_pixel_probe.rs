// Standalone ARM64 Android correctness/benchmark probe. Compile with rustc
// --target aarch64-linux-android -C opt-level=3 and the NDK clang linker.
extern crate self as tja_render;
#[path="../tja-app/src/android_pixels.rs"]
mod android_pixels;
use std::{hint::black_box,time::Instant};
#[inline]
pub fn premultiply_argb(pixel:u32)->u32 {
    let a=pixel>>24;
    if a==255 {return pixel;}
    if a==0 {return 0;}
    let channel=|shift:u32| (((pixel>>shift)&255)*a+127)/255;
    a<<24|channel(16)<<16|channel(8)<<8|channel(0)
}
#[inline(always)]
fn previous_pixel(pixel:u32,premultiply:bool)->u32 {
    let p=if premultiply {premultiply_argb(pixel)} else {pixel};
    (p&0xFF00FF00)|((p&255)<<16)|((p>>16)&255)
}
fn reference_pixel(pixel:u32,premultiply:bool)->u32 {
    let a=pixel>>24;
    let channel=|shift:u32| {let v=(pixel>>shift)&255u32;if premultiply {(v*a+127)/255}else{v}};
    a<<24|channel(0)<<16|channel(8)<<8|channel(16)
}
// The previous four-pixel path, including its partial-alpha scalar fallback.
fn previous(pixels:&mut[u32],premultiply:bool) {
    use std::arch::aarch64::*;
    unsafe {
        let indices=vld1q_u8([2,1,0,3,6,5,4,7,10,9,8,11,14,13,12,15].as_ptr());
        let mut offset=0;
        while offset+4<=pixels.len() {
            let words=vld1q_u32(pixels.as_ptr().add(offset));
            if vmaxvq_u32(words)!=0 {
                let alpha=vshrq_n_u32::<24>(words);
                if !premultiply || vminvq_u32(alpha)==255 {
                    vst1q_u8(pixels.as_mut_ptr().add(offset).cast(),vqtbl1q_u8(vreinterpretq_u8_u32(words),indices));
                    offset+=4;continue;
                }
                let opaque=vceqq_u32(alpha,vdupq_n_u32(255));
                if vminvq_u32(vorrq_u32(opaque,vceqq_u32(alpha,vdupq_n_u32(0))))==u32::MAX {
                    vst1q_u8(pixels.as_mut_ptr().add(offset).cast(),vqtbl1q_u8(vreinterpretq_u8_u32(vandq_u32(words,opaque)),indices));
                } else {
                    for p in &mut pixels[offset..offset+4] {*p=previous_pixel(*p,premultiply);}
                }
            }
            offset+=4;
        }
        for p in &mut pixels[offset..] {*p=previous_pixel(*p,premultiply);}
    }
}
fn verify(input:&[u32]) {
    for premultiply in [false,true] {
        let expected=input.iter().map(|p|reference_pixel(*p,premultiply)).collect::<Vec<_>>();
        let mut actual=input.to_vec();android_pixels::convert_argb_slice(&mut actual,premultiply);assert_eq!(actual,expected);
        let mut old=input.to_vec();previous(&mut old,premultiply);assert_eq!(old,expected);
    }
}
fn bench(name:&str,input:&[u32]) {
    verify(input);
    let mut buffer=input.to_vec();let mut times=[Vec::new(),Vec::new()];
    for index in 0..80 {
        // Alternate order to reduce thermal/order bias. Copy lies outside timing.
        for variant in [index%2,1-index%2] {
            buffer.copy_from_slice(input);
            let start=Instant::now();
            if variant==0 {previous(black_box(&mut buffer),true)} else {android_pixels::convert_argb_slice(black_box(&mut buffer),true)}
            let ns=start.elapsed().as_nanos();black_box(&buffer);
            if index>=16 {times[variant].push(ns);}
        }
    }
    for t in &mut times {t.sort_unstable();}
    let old=times[0][32];let new=times[1][32];
    println!("{{\"case\":\"{name}\",\"pixels\":{},\"samples\":64,\"previous_median_ns\":{old},\"new_median_ns\":{new},\"speedup\":{:.4}}}",input.len(),old as f64/new as f64);
}
fn main() {
    let pairs=(0..256u32).flat_map(|a|(0..256u32).map(move|v|a<<24|v<<16|(255-v)<<8|((v*73+19)&255))).collect::<Vec<_>>();
    verify(&pairs);
    let mut unaligned=(0..100u32).map(|i|i.wrapping_mul(0x1973A59B)).collect::<Vec<_>>();
    unaligned[20]=0x00123456;
    for offset in 0..16 {for len in 0..66 {verify(&unaligned[offset..offset+len]);}}
    let mut seed=0x49B791D3u32;
    for len in [1,15,16,17,31,32,33,1281,921603] {
        let random=(0..len).map(|_|{seed^=seed<<13;seed^=seed>>17;seed^=seed<<5;seed}).collect::<Vec<_>>();verify(&random);
    }
    println!("{{\"correctness\":true,\"channel_alpha_pairs\":65536,\"unaligned_tail_slices\":1056,\"random_cases\":9,\"premultiply_modes\":2}}");
    let size=1280*720;
    bench("transparent",&vec![0;size]);
    bench("opaque",&vec![0xFF3479BD;size]);
    bench("binary-alpha",&(0..size).map(|i|if i%7==0 {0xFF3479BD}else{0}).collect::<Vec<_>>());
    bench("partial-alpha",&(0..size).map(|i|(i as u32).wrapping_mul(0x1973A59B)).collect::<Vec<_>>());
    for path in std::env::args().skip(1) {
        let data=std::fs::read(&path).unwrap();assert_eq!(data.len()%4,0);
        let input=data.as_chunks::<4>().0.iter().map(|p|u32::from_le_bytes(*p)).collect::<Vec<_>>();
        bench("host-lane-gogo-frame",&input);
    }
}
