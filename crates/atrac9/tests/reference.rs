//! The port against the C library it comes from, on real streams: `MURAMASA_AT9_DIR` names a directory of ATRAC9
//! RIFF files (`x.at9`), each next to the samples LibAtrac9 decodes from it (`x.pcm`, interleaved 16-bit
//! little-endian, from a small C program built with `-ffp-contract=off`, as Rust does not fuse multiply-adds).
//! The game's files are not part of the repository; without the variable this test checks nothing.
use atrac9::Decoder;

/// The configuration bytes and the data of an ATRAC9 RIFF file.
fn riff(bytes: &[u8]) -> ([u8; 4], &[u8]) {
    let (mut config, mut data) = (None, None);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let len = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = &bytes[at + 8..(at + 8 + len).min(bytes.len())];
        match &bytes[at..at + 4] {
            b"fmt " => config = Some(body[44..48].try_into().unwrap()),
            b"data" => data = Some(body),
            _ => {}
        }
        at += 8 + len + (len & 1);
    }
    (config.expect("fmt chunk"), data.expect("data chunk"))
}

#[test]
fn every_frame_decodes_to_the_c_librarys_samples() {
    let Some(dir) = std::env::var_os("MURAMASA_AT9_DIR") else {
        return;
    };
    let mut files = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "at9") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let expected: Vec<i16> = std::fs::read(path.with_extension("pcm"))
            .unwrap()
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        let (config, data) = riff(&bytes);
        let mut decoder = Decoder::new(config).unwrap();
        let info = decoder.info();
        let frame = info.frame_samples * info.channels;
        let mut out = vec![0i16; frame];
        let (mut at, mut decoded) = (0, 0);
        while at + info.superframe_bytes <= data.len() {
            // A superframe may end with padding: the next starts at its boundary.
            let superframe = at;
            for _ in 0..info.frames_per_superframe {
                at += decoder
                    .decode_frame(&data[at..], &mut out)
                    .unwrap_or_else(|e| {
                        panic!(
                            "{}: frame {}: {e:?} ({info:?})",
                            path.display(),
                            decoded / frame
                        )
                    });
                let want = &expected[decoded..decoded + frame];
                if out != want {
                    let first = out.iter().zip(want).position(|(a, b)| a != b).unwrap();
                    panic!(
                        "{}: frame {} differs at sample {first}: {} instead of {}",
                        path.display(),
                        decoded / frame,
                        out[first],
                        want[first]
                    );
                }
                decoded += frame;
            }
            at = superframe + info.superframe_bytes;
        }
        assert_eq!(decoded, expected.len(), "{}", path.display());
        files += 1;
    }
    assert!(files > 0, "no .at9 files in MURAMASA_AT9_DIR");
}
