use super::{convert_argb_slice, scale_composite_nearest};

#[test]
fn android_bitmap_conversion_swaps_red_and_blue_without_touching_alpha() {
    let mut pixels = [
        0xFF12_3456,
        0x8033_2211,
        0x0000_FF00,
        0xAA00_00FF,
        0xFF00_0000,
    ];
    convert_argb_slice(&mut pixels, false);
    assert_eq!(
        pixels,
        [
            0xFF56_3412,
            0x8011_2233,
            0x0000_FF00,
            0xAAFF_0000,
            0xFF00_0000
        ]
    );
}

#[test]
fn android_bitmap_conversion_premultiplies_partial_alpha_not_opaque_blocks() {
    let mut pixels = [0xFF123456, 0x80332211, 0x0000FF00, 0xAA0000FF, 0xFF123456];
    convert_argb_slice(&mut pixels, true);
    assert_eq!(pixels, [0xFF563412, 0x8009111A, 0, 0xAAAA0000, 0xFF563412]);
}

#[test]
fn composite_downscale_uses_one_fit_transform_for_all_pixels() {
    let source: Vec<u32> = (0..15).collect();
    let mut destination = [u32::MAX; 6];
    scale_composite_nearest(&source, 5, 3, &mut destination, 3, 2);
    assert_eq!(destination, [0, 2, 4, 10, 12, 14]);
}
