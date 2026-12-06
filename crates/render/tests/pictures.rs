use loader::Memory;
use render::*;

const DATA: u32 = 0x7000_0000;

fn memory() -> Memory {
    let mut m = Memory::new();
    m.map(DATA, 0x1000).unwrap();
    m
}

#[test]
fn the_checksums_match_their_published_test_vectors() {
    assert_eq!(crc32(*b"123456789"), 0xcbf4_3926);
    assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
}

#[test]
fn a_png_has_the_signature_header_data_and_end_chunks() {
    let png = encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert_eq!(&png[8..12], &13u32.to_be_bytes());
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(&png[16..24], &[0, 0, 0, 2, 0, 0, 0, 1], "width and height");
    assert_eq!(&png[24..29], &[8, 6, 0, 0, 0], "8-bit RGBA");
    // The stored deflate stream holds the filter byte and the two pixels.
    let idat = png.windows(4).position(|w| w == b"IDAT").unwrap();
    let body = &png[idat + 4..];
    assert_eq!(&body[..2], &[0x78, 0x01]);
    assert_eq!(
        &body[2..7],
        &[1, 9, 0, 0xf6, 0xff],
        "one final stored block of 9 bytes"
    );
    assert_eq!(&body[7..16], &[0, 255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(&png[png.len() - 12..png.len() - 8], &0u32.to_be_bytes());
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
}

#[test]
fn a_png_larger_than_one_stored_block_splits_into_blocks() {
    let (w, h) = (200u32, 200u32);
    let png = encode_png(w, h, &vec![7u8; (w * h * 4) as usize]);
    let idat = png.windows(4).position(|w| w == b"IDAT").unwrap();
    // 200 rows of 801 bytes = 160200 bytes: three blocks, the first two not final.
    assert_eq!(png[idat + 4 + 2], 0, "the first block is not the last");
    assert!(png.len() > 160_200);
}

#[test]
fn z_order_puts_y_in_the_low_bit_of_each_pair() {
    // 4 x 4: offsets 0..16 in the order (0,0) (0,1) (1,0) (1,1) (0,2) (0,3) (1,2) (1,3) ...
    let order: Vec<(usize, usize)> = {
        let mut v = vec![(0, 0); 16];
        for y in 0..4 {
            for x in 0..4 {
                v[morton(x, y, 4, 4)] = (x, y);
            }
        }
        v
    };
    assert_eq!(
        &order[..8],
        &[
            (0, 0),
            (0, 1),
            (1, 0),
            (1, 1),
            (0, 2),
            (0, 3),
            (1, 2),
            (1, 3)
        ]
    );
}

#[test]
fn z_order_of_a_wide_texture_continues_with_the_longer_side() {
    // 8 x 2: one y bit, three x bits: y0, x0, x1, x2.
    assert_eq!(morton(0, 1, 8, 2), 1);
    assert_eq!(morton(1, 0, 8, 2), 2);
    assert_eq!(morton(2, 0, 8, 2), 4);
    assert_eq!(morton(7, 1, 8, 2), 15);
}

/// The four words of a swizzled BC3 texture of 4 x 4 texels at `DATA`.
fn bc3_words() -> [u32; 4] {
    [1 << 31, (7 << 24) | (2 << 16) | 2, DATA, 0]
}

#[test]
fn a_bc3_block_decodes_its_colour_and_alpha() {
    let mut m = memory();
    // Alpha endpoints 255 and 0, all indices 0 (255); colour endpoints red and blue, all indices 1 (blue).
    let mut block = vec![255u8, 0, 0, 0, 0, 0, 0, 0];
    block.extend(0xf800u16.to_le_bytes());
    block.extend(0x001fu16.to_le_bytes());
    block.extend([0x55, 0x55, 0x55, 0x55]);
    m.write(DATA, &block).unwrap();
    let t = decode_texture(bc3_words(), &m).unwrap();
    assert_eq!((t.width, t.height), (4, 4));
    assert_eq!(t.texel(0, 0), [0, 0, 255, 255]);
    assert_eq!(t.texel(3, 3), [0, 0, 255, 255]);
}

#[test]
fn bc3_alpha_interpolates_between_its_endpoints() {
    let mut m = memory();
    // Endpoints 255 and 0: index 2 is (6*255 + 1*0) / 7 = 218. Index 2 for texel 0 only, then zeros.
    let mut block = vec![255u8, 0, 2, 0, 0, 0, 0, 0];
    block.extend([0u8; 8]);
    m.write(DATA, &block).unwrap();
    let t = decode_texture(bc3_words(), &m).unwrap();
    assert_eq!(t.texel(0, 0)[3], 218);
    assert_eq!(t.texel(1, 0)[3], 255);
}

#[test]
fn bc3_alpha_with_ordered_endpoints_has_zero_and_one_at_the_end() {
    let mut m = memory();
    // Endpoints 10 and 20 (a0 <= a1): index 6 is 0 and index 7 is 255; texel 0 has index 6, texel 1 index 7.
    let mut block = vec![10u8, 20, 0b0011_1110, 0, 0, 0, 0, 0];
    block.extend([0u8; 8]);
    m.write(DATA, &block).unwrap();
    let t = decode_texture(bc3_words(), &m).unwrap();
    assert_eq!(t.texel(0, 0)[3], 0, "index 6");
    assert_eq!(t.texel(1, 0)[3], 255, "index 7");
}

#[test]
fn bc1_with_ordered_endpoints_has_a_transparent_fourth_colour() {
    let mut m = memory();
    let mut block = Vec::new();
    block.extend(0x0000u16.to_le_bytes());
    block.extend(0xffffu16.to_le_bytes());
    block.extend([0xff, 0xff, 0xff, 0xff]);
    m.write(DATA, &block).unwrap();
    let words = [1 << 31, (5 << 24) | (2 << 16) | 2, DATA, 0];
    let t = decode_texture(words, &m).unwrap();
    assert_eq!(t.texel(0, 0), [0, 0, 0, 0]);
}

#[test]
fn a_texture_that_cannot_be_read_or_is_unsupported_is_none() {
    let m = memory();
    assert!(
        decode_texture([1 << 31, (7 << 24) | (2 << 16) | 2, 0x1000_0000, 0], &m).is_none(),
        "unmapped data"
    );
    assert!(
        decode_texture([0, (0x1c << 24) | (2 << 16) | 2, DATA, 0], &m).is_none(),
        "unsupported format"
    );
    assert!(
        decode_texture([0, (2 << 29) | (0x0c << 24), DATA, 0], &m).is_none(),
        "cube maps are not supported yet"
    );
}

#[test]
fn a_linear_rgba_texture_reads_row_by_row_with_its_component_order() {
    let mut m = memory();
    // 2 x 1, linear, U8U8U8U8 ABGR (bytes R, G, B, A).
    m.write(DATA, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    let words = [0, (3 << 29) | (0x0c << 24) | (1 << 12), DATA, 0];
    let t = decode_texture(words, &m).unwrap();
    assert_eq!(t.texel(0, 0), [1, 2, 3, 4]);
    assert_eq!(t.texel(1, 0), [5, 6, 7, 8]);
    assert_eq!(t.texel(9, -4), [5, 6, 7, 8], "reads clamp to the edge");
}

#[test]
fn the_constant_one_swizzle_modes_give_an_opaque_texel_with_the_named_component_order() {
    let mut m = memory();
    m.write(DATA, &[10, 20, 30, 40]).unwrap();
    // Linear 1 x 1 U8U8U8U8, swizzle modes 4..7 in word 3 (bits 28..30).
    let texel = |mode: u32| {
        let words = [0, (3 << 29) | (0x0c << 24), DATA, mode << 28];
        decode_texture(words, &m).unwrap().texel(0, 0)
    };
    assert_eq!(texel(4), [10, 20, 30, 255], "1BGR");
    assert_eq!(texel(5), [30, 20, 10, 255], "1RGB");
    assert_eq!(texel(6), [40, 30, 20, 255], "RGB1");
    assert_eq!(texel(7), [20, 30, 40, 255], "BGR1");
    assert_eq!(texel(3), [20, 30, 40, 10], "BGRA is still its own mode");
}
