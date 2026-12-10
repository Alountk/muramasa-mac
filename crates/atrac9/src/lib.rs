//! An ATRAC9 decoder: the codec of the game's sounds (`docs/audio-survey.md`).
//!
//! A port to Rust of LibAtrac9's C decoder (<https://github.com/Thealexbarney/LibAtrac9>, commit `efca2e3`, MIT,
//! Copyright (c) 2018 Alex Barney; the licence is in `LICENSE-LibAtrac9`). It decodes the same frames to the same
//! samples: `tests/reference.rs` compares the two on the game's own files when they are at hand.
//!
//! A stream is described by four bytes of configuration (in a RIFF file, the last four of the `fmt ` chunk's
//! extension) and is cut into superframes of `superframe_bytes`, each holding `frames_per_superframe` frames of
//! `frame_samples` samples per channel. [`Decoder::decode_frame`] decodes one frame at a time, in order.
mod bits;
mod dsp;
mod frame;
mod huffman;
mod huffman_tables;
mod tables;

use bits::Bits;
use tables::{
    BlockType, CHANNEL_CONFIGS, SAMPLE_RATES, SAMPLING_RATE_INDEX_TO_FRAME_SAMPLES_POWER,
};

/// Why a configuration or a frame was refused (the C library's status codes, by name).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    BadConfigData,
    SuperframeFlagInvalid,
    ReuseBandParamsInvalid,
    BandParamsInvalid,
    GradientBoundaryInvalid,
    GradientStartUnitOutOfBounds,
    GradientEndUnitOutOfBounds,
    GradientStartValueOutOfBounds,
    GradientEndValueOutOfBounds,
    GradientEndUnitInvalid,
    ScaleFactorModeInvalid,
    ScaleFactorOutOfBounds,
    ExtensionDataInvalid,
    /// A unit's precision runs past the quantiser's step tables (the C library reads past them).
    PrecisionOutOfBounds,
    /// The frame reads past the end of the bytes given.
    FrameTooShort,
    /// The output buffer holds fewer than `frame_samples * channels` samples.
    OutputTooSmall,
}

/// What a configuration describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Info {
    pub channels: usize,
    pub sample_rate: u32,
    pub frame_bytes: usize,
    pub frames_per_superframe: usize,
    pub superframe_bytes: usize,
    /// Samples per channel in one frame.
    pub frame_samples: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Config {
    pub info: Info,
    pub sample_rate_index: usize,
    pub high_sample_rate: bool,
    pub frame_samples_power: u32,
    pub blocks: &'static [BlockType],
}

impl Config {
    fn parse(data: [u8; 4]) -> Result<Config, Error> {
        let mut br = Bits::new(&data);
        let header = br.read(8);
        let sample_rate_index = br.read(4) as usize;
        let channel_config_index = br.read(3) as usize;
        let validation = br.read(1);
        let frame_bytes = br.read(11) as usize + 1;
        let superframe_index = br.read(2) as usize;
        if header != 0xfe || validation != 0 || channel_config_index >= CHANNEL_CONFIGS.len() {
            return Err(Error::BadConfigData);
        }
        let blocks = CHANNEL_CONFIGS[channel_config_index];
        let frame_samples_power = SAMPLING_RATE_INDEX_TO_FRAME_SAMPLES_POWER[sample_rate_index];
        Ok(Config {
            info: Info {
                channels: blocks.iter().map(|b| b.channels()).sum(),
                sample_rate: SAMPLE_RATES[sample_rate_index],
                frame_bytes,
                frames_per_superframe: 1 << superframe_index,
                superframe_bytes: frame_bytes << superframe_index,
                frame_samples: 1 << frame_samples_power,
            },
            sample_rate_index,
            high_sample_rate: sample_rate_index > 7,
            frame_samples_power,
            blocks,
        })
    }
}

/// A decoder of one stream. Frames carry state from one to the next (the overlap of the transform, the noise
/// generator, the band parameters a frame may reuse), so a stream's frames go through one decoder, in order.
pub struct Decoder {
    config: Config,
    index_in_superframe: usize,
    blocks: Vec<frame::Block>,
    mdct: dsp::Imdct,
}

impl Decoder {
    pub fn new(config: [u8; 4]) -> Result<Decoder, Error> {
        let config = Config::parse(config)?;
        let blocks = config
            .blocks
            .iter()
            .map(|&kind| frame::Block::new(kind))
            .collect();
        let mdct = dsp::Imdct::new(config.frame_samples_power);
        Ok(Decoder {
            config,
            index_in_superframe: 0,
            blocks,
            mdct,
        })
    }

    pub fn info(&self) -> Info {
        self.config.info
    }

    /// Decodes the frame at the start of `data` into `out` (`frame_samples` samples per channel, interleaved) and
    /// returns how many bytes of `data` it took.
    pub fn decode_frame(&mut self, data: &[u8], out: &mut [i16]) -> Result<usize, Error> {
        let info = self.config.info;
        if out.len() < info.frame_samples * info.channels {
            return Err(Error::OutputTooSmall);
        }
        // Unpacked into a copy: a frame that is refused leaves the decoder as it was.
        let mut blocks = self.blocks.clone();
        let mut br = Bits::new(data);
        for block in &mut blocks {
            block.unpack(&self.config, &mut br)?;
            if block.params.first_in_superframe && self.index_in_superframe != 0 {
                return Err(Error::SuperframeFlagInvalid);
            }
        }
        // The reader gives zeros past the end, so that a code's lookahead may run past it; what the frame took may
        // not.
        if br.position > data.len() * 8 {
            return Err(Error::FrameTooShort);
        }
        self.blocks = blocks;
        self.index_in_superframe = (self.index_in_superframe + 1) % info.frames_per_superframe;
        for block in &mut self.blocks {
            dsp::decode_block(block, &self.config, &self.mdct);
        }
        let mut channel = 0;
        for block in &self.blocks {
            for ch in &block.channels {
                for (s, &v) in ch.pcm[..info.frame_samples].iter().enumerate() {
                    out[s * info.channels + channel] = to_i16(v);
                }
                channel += 1;
            }
        }
        Ok(br.position / 8)
    }
}

/// The C library's `Clamp16(Round(x))`: halves round up.
fn to_i16(x: f64) -> i16 {
    (x + 0.5).floor().clamp(-32768.0, 32767.0) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_configuration_of_the_games_mono_streams() {
        // 0xfe, 48 kHz (index 7), one mono block, 56-byte frames, four frames a superframe.
        let info = Decoder::new([0xfe, 0x70, 0x1b, 0x80 | 0x10])
            .unwrap()
            .info();
        assert_eq!(info.channels, 1);
        assert_eq!(info.sample_rate, 48000);
        assert_eq!(info.frame_samples, 256);
    }

    #[test]
    fn a_configuration_without_its_header_or_with_the_validation_bit_set_is_refused() {
        assert_eq!(
            Decoder::new([0xff, 0x70, 0x1b, 0x80]).err(),
            Some(Error::BadConfigData)
        );
        assert_eq!(
            Decoder::new([0xfe, 0x71, 0x1b, 0x80]).err(),
            Some(Error::BadConfigData)
        );
    }

    #[test]
    fn an_output_shorter_than_a_frame_is_refused() {
        let mut d = Decoder::new([0xfe, 0x70, 0x1b, 0x80]).unwrap();
        let mut out = [0i16; 255];
        assert_eq!(
            d.decode_frame(&[0; 56], &mut out),
            Err(Error::OutputTooSmall)
        );
    }

    #[test]
    fn rounding_and_clamping_match_the_c_library() {
        assert_eq!(to_i16(1.5), 2);
        assert_eq!(to_i16(-1.5), -1);
        assert_eq!(to_i16(-1.6), -2);
        assert_eq!(to_i16(40000.0), 32767);
        assert_eq!(to_i16(-40000.0), -32768);
    }

    /// Writes fields most significant bit first, as a frame holds them.
    #[derive(Default)]
    struct Frame {
        bits: Vec<bool>,
    }

    impl Frame {
        fn put(mut self, bits: u32, value: u32) -> Frame {
            for i in (0..bits).rev() {
                self.bits.push(value >> i & 1 != 0);
            }
            self
        }

        /// The frame in bytes, followed by zeros up to `len`.
        fn bytes(&self, len: usize) -> Vec<u8> {
            let mut out = vec![0u8; len.max(self.bits.len().div_ceil(8))];
            for (i, &b) in self.bits.iter().enumerate() {
                out[i / 8] |= u8::from(b) << (7 - i % 8);
            }
            out
        }
    }

    /// 48 kHz, one mono block, one frame a superframe.
    const MONO: [u8; 4] = [0xfe, 0x70, 0x1b, 0x80];

    /// The start of a mono block: first in its superframe, new band parameters.
    fn mono_block(band_count_code: u32, extension_band_code: Option<u32>) -> Frame {
        let f = Frame::default().put(1, 0).put(1, 0).put(4, band_count_code);
        match extension_band_code {
            Some(code) => f.put(1, 1).put(4, code),
            None => f.put(1, 0),
        }
    }

    #[test]
    fn a_frame_whose_precision_runs_past_the_fine_step_table_is_refused() {
        // Three bands (ten units), a flat gradient of 0 with a boundary of 1, and unit 0 at scale factor 31: the
        // precision comes to 32, 17 past the coarse limit, where the fine step table has 16 entries.
        let mut f = mono_block(0, None)
            .put(2, 0) // gradient mode
            .put(6, 0) // start unit
            .put(6, 0) // end unit - 1
            .put(5, 0) // start value
            .put(5, 0) // end value
            .put(4, 1) // boundary
            .put(1, 0) // no extension data
            .put(2, 1) // scale factors: fixed length
            .put(2, 3); // of 5 bits
        f = f.put(5, 31);
        for _ in 1..10 {
            f = f.put(5, 0);
        }
        let mut d = Decoder::new(MONO).unwrap();
        let mut out = [0i16; 256];
        assert_eq!(
            d.decode_frame(&f.bytes(256), &mut out),
            Err(Error::PrecisionOutOfBounds)
        );
    }

    /// A mono frame of 8 bands (16 units) with band extension to band 8, scale factors 0, and the given extension
    /// header: `mode`, then `length` bits of data holding `values`.
    fn bex_frame(mode: u32, length: u32, values: &[(u32, u32)]) -> Vec<u8> {
        let mut f = mono_block(5, Some(5))
            .put(2, 0)
            .put(6, 0)
            .put(6, 0)
            .put(5, 0)
            .put(5, 0)
            .put(4, 0)
            .put(1, 0) // the skipped bit of a mono block's second header
            .put(1, 1) // extension data
            .put(2, mode)
            .put(5, length);
        for &(bits, value) in values {
            f = f.put(bits, value);
        }
        f = f.put(2, 1).put(2, 3);
        for _ in 0..16 {
            f = f.put(5, 0);
        }
        f.bytes(256)
    }

    #[test]
    fn an_empty_extension_after_one_with_data_decodes() {
        // Mode 2 leaves a value of 40 (6 bits); mode 3 with no data then names tables of 16 entries by the values
        // left behind, as the C library does. Values past a table read as zero instead of past its end.
        let mut d = Decoder::new(MONO).unwrap();
        let mut out = [0i16; 256];
        d.decode_frame(&bex_frame(2, 12, &[(6, 40), (6, 0)]), &mut out)
            .unwrap();
        d.decode_frame(&bex_frame(3, 0, &[]), &mut out).unwrap();
    }

    #[test]
    fn a_frame_that_needs_more_bytes_than_given_is_refused_and_changes_nothing() {
        let short = [0, 0, 0, 0, 4];
        let mut whole = short.to_vec();
        whole.resize(64, 0);
        let mut d = Decoder::new(MONO).unwrap();
        let mut out = [0i16; 256];
        assert_eq!(d.decode_frame(&short, &mut out), Err(Error::FrameTooShort));
        let used = d.decode_frame(&whole, &mut out).unwrap();
        let mut fresh = Decoder::new(MONO).unwrap();
        let mut expected = [0i16; 256];
        assert_eq!(fresh.decode_frame(&whole, &mut expected), Ok(used));
        assert_eq!(out, expected);
        assert!(used > short.len());
    }

    #[test]
    fn a_fine_precision_past_the_table_on_a_unit_the_channel_does_not_code_is_left_alone() {
        // A stereo block of 12 units whose second channel codes only the first 10. That channel's unit 10 has scale
        // factor 31 over a gradient of 0 at the boundary, a fine precision of 17 that is never used: the C library
        // decodes the frame, and so must this.
        let books = &crate::huffman::codebooks().scale_factors_signed[5];
        let book = books.as_ref().unwrap().book;
        let distance = |f: Frame, d: i32| {
            let i = (d & ((1 << book.value_bits) - 1)) as usize;
            f.put(u32::from(book.bits[i]), u32::from(book.codes[i]))
        };
        let mut f = Frame::default()
            .put(1, 0)
            .put(1, 0)
            .put(4, 1) // 4 bands, 12 units
            .put(4, 0) // stereo from band 3, unit 10
            .put(1, 0) // no band extension
            .put(2, 0)
            .put(6, 0)
            .put(6, 0)
            .put(5, 0)
            .put(5, 0)
            .put(4, 12) // boundary over every unit
            .put(1, 0) // channel 0 primary
            .put(1, 0) // no joint stereo signs
            .put(1, 0) // no extension data
            .put(2, 1)
            .put(2, 3);
        // Channel 0: scale factors of 10 give precision 11, read as 12-bit values: 32 coefficients in 12 units.
        for _ in 0..12 {
            f = f.put(5, 10);
        }
        for _ in 0..32 {
            f = f.put(12, 0);
        }
        // Channel 1: distances to channel 0's scale factors, 5-bit book; unit 10 comes to 31.
        f = f.put(2, 1).put(2, 3);
        for unit in 0..12 {
            f = distance(f, if unit == 10 { -11 } else { 0 });
        }
        for _ in 0..24 {
            f = f.put(12, 0);
        }
        let mut d = Decoder::new([0xfe, 0x74, 0x1b, 0x80]).unwrap();
        let mut out = [0i16; 512];
        let result = d.decode_frame(&f.bytes(256), &mut out);
        assert!(result.is_ok(), "{result:?}");
    }
}
