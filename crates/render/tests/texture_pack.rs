//! A replacement installed for a texture is what the decoder hands out. Its own test binary: the folder is installed
//! once per process.

use loader::Memory;

/// A 4 x 4 `U8U8U8U8` linear texture at 0x1000.
const WORDS: [u32; 4] = [0, 3 << 29 | 0x0c << 24 | 3 << 12 | 3, 0x1000, 0];

#[test]
fn the_installed_replacement_is_decoded_instead_of_the_game_s_texture() {
    let dir = std::env::temp_dir().join(format!("muramasa-pack-decode-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The hash of 64 bytes of 7, as the decoder takes it of the game's bytes.
    std::fs::write(
        dir.join("49d1144165617437_4x4_8x8.rgba"),
        vec![9u8; 8 * 8 * 4],
    )
    .unwrap();
    render::replace_textures_from(&dir);
    let mut memory = Memory::default();
    memory.map(0x1000, 0x1000).unwrap();
    memory.write(0x1000, &[7u8; 64]).unwrap();
    let texture = render::decode_texture(WORDS, &memory).unwrap();
    assert_eq!((texture.width, texture.height), (8, 8));
    assert_eq!(texture.rgba[..4], [9, 9, 9, 9]);
    let _ = std::fs::remove_dir_all(&dir);
}
