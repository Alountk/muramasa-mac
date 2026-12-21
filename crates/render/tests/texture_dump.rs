//! With a folder named, every texture the game draws is written there once, as the game has it. Its own test binary:
//! the folder is set once per process.

use loader::Memory;

/// A 4 x 4 `U8U8U8U8` linear texture at 0x1000.
const WORDS: [u32; 4] = [0, 3 << 29 | 0x0c << 24 | 3 << 12 | 3, 0x1000, 0];

fn memory_of(fill: u8) -> Memory {
    let mut memory = Memory::default();
    memory.map(0x1000, 0x1000).unwrap();
    memory.write(0x1000, &[fill; 64]).unwrap();
    memory
}

#[test]
fn a_texture_is_written_once_under_its_hash_and_size_and_nothing_else_is() {
    let dir = std::env::temp_dir().join(format!("muramasa-dump-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // The folder is made when the first picture is written, and a picture already there is the player's to keep.
    render::dump_textures_to(&dir);
    let seven = dir.join("49d1144165617437_4x4.png");
    assert!(
        !dir.exists(),
        "nothing is written before a texture is drawn"
    );

    // Even with a replacement installed the game's own picture is what is written.
    let texture = render::decode_texture(WORDS, &memory_of(7)).unwrap();
    assert_eq!((texture.width, texture.height), (4, 4));
    let bytes = std::fs::read(&seven).unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "it is a PNG");
    assert_eq!(
        bytes,
        render::encode_png(4, 4, &[7u8; 64]),
        "of the game's pixels"
    );

    // Drawn again, it is not written again; one the player already has is left as it is.
    std::fs::write(&seven, b"the player's own").unwrap();
    render::decode_texture(WORDS, &memory_of(7)).unwrap();
    assert_eq!(std::fs::read(&seven).unwrap(), b"the player's own");

    // Another texture is another file, and only the pictures are in the folder (no half-written file).
    render::decode_texture(WORDS, &memory_of(9)).unwrap();
    let names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|n| n.ends_with(".png")), "{names:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
