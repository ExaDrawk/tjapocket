//! Colour description of a decoded picture, shared by the decoders and the conversion.

/// The colour information of a picture (H.264 VUI values, Annex E).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoColor {
    pub full_range: bool,
    /// Value 2 means unspecified.
    pub primaries: u8,
    pub transfer_characteristics: u8,
    pub matrix_coefficients: u8,
}

impl Default for VideoColor {
    fn default() -> Self {
        Self {
            full_range: false,
            primaries: 2,
            transfer_characteristics: 2,
            matrix_coefficients: 2,
        }
    }
}
