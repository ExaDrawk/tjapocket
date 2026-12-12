//! A decoded picture as tightly packed planar 4:2:0 YUV.
//!
//! The MediaCodec output arrives as an `AImage` with device-specific row/pixel strides and a crop
//! rect. It is reduced to this plain picture (display size, no padding) and then goes through the
//! RGBA conversion in [`crate::convert`].

use crate::color::VideoColor;

/// Display-sized planar YUV 4:2:0, 8 bit, tightly packed (Y: width x height, Cb/Cr: width/2 x height/2).
pub(crate) struct Picture {
    pub width: usize,
    pub height: usize,
    pub y: Vec<u8>,
    pub cb: Vec<u8>,
    pub cr: Vec<u8>,
    pub color: VideoColor,
}

impl Picture {
    pub(crate) fn new(width: usize, height: usize, color: VideoColor) -> Picture {
        let (cw, ch) = (width / 2, height / 2);
        Picture {
            width,
            height,
            y: vec![0; width * height],
            cb: vec![128; cw * ch],
            cr: vec![128; cw * ch],
            color,
        }
    }

    fn rows(&self) -> (Vec<&[u8]>, Vec<&[u8]>, Vec<&[u8]>) {
        let cw = self.width / 2;
        (
            self.y.chunks_exact(self.width).collect(),
            self.cb.chunks_exact(cw).collect(),
            self.cr.chunks_exact(cw).collect(),
        )
    }

    /// Converts to RGBA8 with the shared conversion (same result as the decoder's own `to_rgba` path).
    pub(crate) fn to_rgba(&self) -> Result<Vec<u8>, &'static str> {
        let mut out = vec![0u8; self.width * self.height * 4];
        let (ys, cbs, crs) = self.rows();
        crate::convert::convert_rows_into(
            self.width,
            self.height,
            &ys,
            &cbs,
            &crs,
            &self.color,
            &mut out,
        )?;
        Ok(out)
    }
}

/// The colour description from a MediaCodec output format (NDK `MediaFormat` keys
/// `color-standard`, `color-range`; the values of Java's `MediaFormat.COLOR_STANDARD_*` and
/// `COLOR_RANGE_*`, present since API 24).
///
/// MediaCodec decodes the bitstream but does not hand its VUI over. The output format carries the
/// colour standard and range instead, so the same coefficients the decoder's VUI path uses are
/// chosen here. Anything unknown falls back to [`VideoColor::default`] (unspecified, which the
/// conversion treats as the BT.601 coefficients).
pub(crate) fn color_from_format(standard: i32, range: i32) -> VideoColor {
    let (primaries, matrix) = match standard {
        1 => (1, 1), // COLOR_STANDARD_BT709
        2 => (5, 6), // COLOR_STANDARD_BT601_PAL
        3 => (6, 5), // COLOR_STANDARD_BT601_NTSC
        6 => (9, 9), // COLOR_STANDARD_BT2020
        _ => return VideoColor::default(),
    };
    VideoColor {
        // COLOR_RANGE_FULL is 1; unspecified (0) and limited (2) are limited range.
        full_range: range == 1,
        primaries,
        transfer_characteristics: 1,
        matrix_coefficients: matrix,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_output_format_color_standard_maps_to_its_matrix() {
        assert_eq!(color_from_format(1, 2).matrix_coefficients, 1);
        assert_eq!(color_from_format(2, 2).matrix_coefficients, 6);
        assert_eq!(color_from_format(3, 2).matrix_coefficients, 5);
        assert_eq!(color_from_format(6, 2).matrix_coefficients, 9);
        assert!(!color_from_format(1, 2).full_range);
        assert!(color_from_format(1, 1).full_range);
        // Unknown: the decoder default, never a panic.
        assert_eq!(color_from_format(0, 0), VideoColor::default());
        assert_eq!(color_from_format(99, 99), VideoColor::default());
    }

    #[test]
    fn a_flat_picture_converts_to_the_expected_grey() {
        // Limited range Y=16 is black, Y=235 is white, neutral chroma.
        let mut black = Picture::new(4, 4, VideoColor::default());
        black.y.fill(16);
        let rgba = black.to_rgba().expect("converts");
        assert_eq!(&rgba[..4], &[0, 0, 0, 255]);
        let mut white = Picture::new(4, 4, VideoColor::default());
        white.y.fill(235);
        let rgba = white.to_rgba().expect("converts");
        assert!(rgba[..3].iter().all(|&v| v >= 250), "{:?}", &rgba[..4]);
    }
}
