//! Table form of [`crate::blend`] for an opaque destination.
//!
//! Every 8-bit source alpha needs one alpha factor and one premultiplied value per channel. Both are
//! computed here with the same float expressions `blend` uses, so a table lookup returns the same bits
//! as calling `blend(dst, r, g, b, a as f32 / 255.0)` (checked exhaustively in the tests below). It only
//! removes the per-pixel float work from the hot compositing loops.

use std::sync::OnceLock;

struct Table {
    /// `(alpha * 255 + 0.5)` clamped, per alpha byte.
    alpha8: [u32; 256],
    /// `(channel * alpha + 0.5) as u32` per alpha byte and channel value; always 0..=255.
    premultiplied: Vec<[u8; 256]>,
}

/// Builds the table now, once per process. A drawing context calls it when it is created, so the
/// first draw of a frame does not pay for the allocation of the table.
pub(crate) fn warm() {
    let _ = table();
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut alpha8 = [0u32; 256];
        let mut premultiplied = vec![[0u8; 256]; 256];
        for a in 0..256u32 {
            let alpha = a as f32 / 255.0;
            alpha8[a as usize] = (alpha * 255.0 + 0.5).clamp(0.0, 255.0) as u32;
            for channel in 0..256u32 {
                premultiplied[a as usize][channel as usize] =
                    (channel as f32 * alpha + 0.5) as u32 as u8;
            }
        }
        Table {
            alpha8,
            premultiplied,
        }
    })
}

/// `blend(dst, r, g, b, alpha_byte as f32 / 255.0)` for a destination whose alpha byte is 255.
/// Caller guarantees `dst >> 24 == 255` and `alpha_byte` is not 0 (0 leaves the destination unchanged).
#[inline]
pub(crate) fn blend_opaque_dst(dst: u32, r: u32, g: u32, b: u32, alpha_byte: u32) -> u32 {
    let table = table();
    let a = alpha_byte as usize;
    let inverse = 255 - table.alpha8[a];
    let premultiplied = &table.premultiplied[a];
    let channel = |old: u32, new: u32| {
        ((old * inverse + premultiplied[new as usize] as u32 * 255 + 127) / 255).min(255)
    };
    0xFF00_0000
        | (channel((dst >> 16) & 0xFF, r) << 16)
        | (channel((dst >> 8) & 0xFF, g) << 8)
        | channel(dst & 0xFF, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every alpha byte, every source channel value and every destination channel value: the table
    /// and `blend` agree bit for bit (the channels are independent, so each one is exercised in full).
    #[test]
    fn table_matches_blend_for_every_alpha_byte_and_channel_value() {
        for a in 0..=255u32 {
            let alpha = a as f32 / 255.0;
            for source in 0..=255u32 {
                for old in 0..=255u32 {
                    let dst = 0xFF00_0000 | old << 16 | (255 - old) << 8 | old;
                    let expected = crate::blend(dst, source, 255 - source, source, alpha);
                    let actual = blend_opaque_dst(dst, source, 255 - source, source, a);
                    assert_eq!(actual, expected, "alpha {a} source {source} old {old}");
                }
            }
        }
    }
}
