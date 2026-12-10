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
        let mut br = Bits::new(data);
        for block in &mut self.blocks {
            block.unpack(&self.config, &mut br)?;
            if block.params.first_in_superframe && self.index_in_superframe != 0 {
                return Err(Error::SuperframeFlagInvalid);
            }
        }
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
}
