//! From quantised spectra to samples: dequantisation, intensity stereo, scaling, band extension and the inverse
//! MDCT. Ported from LibAtrac9's `quantization.c`, `decoder.c`, `band_extension.c`, `imdct.c` and `decinit.c`
//! (MIT, Copyright (c) 2018 Alex Barney).
// The loops index several arrays by the same coefficient, as the C code does.
#![allow(clippy::needless_range_loop)]
use crate::frame::{Block, Channel, Params};
use crate::tables::*;
use crate::Config;
use std::f64::consts::PI;

/// Runs the stages after unpacking on one block, leaving each channel's samples in `pcm`.
pub(crate) fn decode_block(block: &mut Block, config: &Config, mdct: &Imdct) {
    for channel in &mut block.channels {
        dequantize(channel);
    }
    apply_intensity_stereo(block);
    for channel in &mut block.channels {
        scale_spectrum(channel, &block.params);
    }
    if block.params.band_extension_enabled && block.params.has_extension_data {
        for channel in &mut block.channels {
            apply_band_extension(channel, &block.params);
        }
    }
    let size = config.info.frame_samples;
    for channel in &mut block.channels {
        mdct.run(
            &channel.spectra,
            &mut channel.pcm,
            &mut channel.imdct_previous,
            size,
        );
    }
}

fn dequantize(channel: &mut Channel) {
    channel.spectra = [0.0; 256];
    for band in 0..channel.coded_quant_units {
        let start = QUANT_UNIT_TO_COEFF_INDEX[band];
        let step = QUANTIZER_STEP_SIZE[channel.precisions[band] as usize];
        let fine = QUANTIZER_FINE_STEP_SIZE[channel.precisions_fine[band] as usize];
        for sb in start..start + QUANT_UNIT_TO_COEFF_COUNT[band] {
            let coarse = f64::from(channel.quantized_spectra[sb]) * step;
            let fine = f64::from(channel.quantized_spectra_fine[sb]) * fine;
            channel.spectra[sb] = coarse + fine;
        }
    }
}

fn apply_intensity_stereo(block: &mut Block) {
    let p = &block.params;
    if p.kind != BlockType::Stereo || p.stereo_quantization_unit >= p.quantization_unit_count {
        return;
    }
    let (source, dest) = if p.primary_channel_index == 0 {
        (0, 1)
    } else {
        (1, 0)
    };
    let source_spectra = block.channels[source].spectra;
    let dest = &mut block.channels[dest];
    for i in p.stereo_quantization_unit..p.quantization_unit_count {
        let sign = p.joint_stereo_signs[i];
        for sb in QUANT_UNIT_TO_COEFF_INDEX[i]..QUANT_UNIT_TO_COEFF_INDEX[i + 1] {
            dest.spectra[sb] = if sign > 0 {
                -source_spectra[sb]
            } else {
                source_spectra[sb]
            };
        }
    }
}

fn scale_spectrum(channel: &mut Channel, p: &Params) {
    for i in 0..p.quantization_unit_count {
        let scale = SPECTRUM_SCALE[channel.scale_factors[i] as usize];
        for sb in QUANT_UNIT_TO_COEFF_INDEX[i]..QUANT_UNIT_TO_COEFF_INDEX[i + 1] {
            channel.spectra[sb] *= scale;
        }
    }
}

/// The noise generator of band extension: seeded once per channel, from the first frame that needs it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rng {
    a: u16,
    b: u16,
    c: u16,
    d: u16,
}

impl Rng {
    fn new(seed: u16) -> Rng {
        let start = 0x4d93i32.wrapping_mul(i32::from(seed ^ (seed >> 14)));
        Rng {
            a: (3i32.wrapping_sub(start)) as u16,
            b: (2i32.wrapping_sub(start)) as u16,
            c: (1i32.wrapping_sub(start)) as u16,
            d: (0i32.wrapping_sub(start)) as u16,
        }
    }

    fn next(&mut self) -> u16 {
        let t = self.d ^ (self.d << 5);
        self.d = self.c;
        self.c = self.b;
        self.b = self.a;
        self.a = t ^ self.a ^ ((t ^ (self.a >> 5)) >> 4);
        self.a
    }
}

fn add_noise(channel: &mut Channel, index: usize, count: usize) {
    let sf = &channel.scale_factors;
    let seed = (543 * (sf[8] + sf[12] + sf[15] + 1)) as u16;
    let rng = channel.rng.get_or_insert_with(|| Rng::new(seed));
    for s in &mut channel.spectra[index..index + count] {
        *s = f64::from(rng.next()) / 65535.0 * 2.0 - 1.0;
    }
}

fn scale_bex_units(spectra: &mut [f64; 256], scales: &[f64; 6], start: usize, total: usize) {
    for i in start..total {
        for k in QUANT_UNIT_TO_COEFF_INDEX[i]..QUANT_UNIT_TO_COEFF_INDEX[i + 1] {
            spectra[k] *= scales[i - start];
        }
    }
}

fn fill_high_frequencies(spectra: &mut [f64; 256], a: usize, b: usize, c: usize, total: usize) {
    for i in 0..b - a {
        spectra[a + i] = spectra[a - i - 1];
    }
    for i in 0..c - b {
        spectra[b + i] = spectra[b - i - 1];
    }
    for i in 0..total - c {
        spectra[c + i] = spectra[c - i - 1];
    }
}

fn apply_band_extension(channel: &mut Channel, p: &Params) {
    let group_a_unit = p.quantization_unit_count;
    let (group_b_unit, group_c_unit, band_count) = BEX_GROUP_INFO[group_a_unit - 13];
    let total_units = group_c_unit.max(22);
    let bex_units = total_units - group_a_unit;
    let a_bin = QUANT_UNIT_TO_COEFF_INDEX[group_a_unit];
    let b_bin = QUANT_UNIT_TO_COEFF_INDEX[group_b_unit];
    let c_bin = QUANT_UNIT_TO_COEFF_INDEX[group_c_unit];
    let total_bins = QUANT_UNIT_TO_COEFF_INDEX[total_units];
    fill_high_frequencies(&mut channel.spectra, a_bin, b_bin, c_bin, total_bins);
    let v = channel.bex_values.map(|v| v as usize);
    // Short rows of the mode 0 tables are zero past their values, as in C. A frame whose extension carries no data
    // names entries by the values an earlier frame left; one past a table reads as zero, where C reads past it.
    let at = |row: &[f64], i: usize| row.get(i).copied().unwrap_or(0.0);
    let mut scales = [0.0f64; 6];
    match channel.bex_mode {
        0 => {
            match band_count {
                3 => {
                    let t = &BEX_MODE0_BANDS3;
                    scales[..5].copy_from_slice(&[
                        at(t[0], v[0]),
                        at(t[1], v[0]),
                        at(t[2], v[1]),
                        at(t[3], v[2]),
                        at(t[4], v[3]),
                    ]);
                }
                4 => {
                    let t = &BEX_MODE0_BANDS4;
                    scales[..5].copy_from_slice(&[
                        at(t[0], v[0]),
                        at(t[1], v[0]),
                        at(t[2], v[1]),
                        at(t[3], v[2]),
                        at(t[4], v[3]),
                    ]);
                }
                5 => {
                    let t = &BEX_MODE0_BANDS5;
                    scales[..3].copy_from_slice(&[at(t[0], v[0]), at(t[1], v[1]), at(t[2], v[1])]);
                }
                _ => {}
            }
            scales[bex_units - 1] = SPECTRUM_SCALE[channel.scale_factors[group_a_unit] as usize];
            add_noise(
                channel,
                QUANT_UNIT_TO_COEFF_INDEX[total_units - 1],
                QUANT_UNIT_TO_COEFF_COUNT[total_units - 1],
            );
            scale_bex_units(&mut channel.spectra, &scales, group_a_unit, total_units);
        }
        1 => {
            for i in group_a_unit..total_units {
                scales[i - group_a_unit] = SPECTRUM_SCALE[channel.scale_factors[i] as usize];
            }
            add_noise(channel, a_bin, total_bins - a_bin);
            scale_bex_units(&mut channel.spectra, &scales, group_a_unit, total_units);
        }
        2 => {
            let (a, b) = (at(&BEX_MODE2_SCALE, v[0]), at(&BEX_MODE2_SCALE, v[1]));
            for s in &mut channel.spectra[a_bin..b_bin] {
                *s *= a;
            }
            for s in &mut channel.spectra[b_bin..c_bin] {
                *s *= b;
            }
        }
        3 => {
            let rate = 2f64.powf(at(&BEX_MODE3_RATE, v[1]));
            let mut scale = at(&BEX_MODE3_INITIAL, v[0]);
            for s in &mut channel.spectra[a_bin..total_bins] {
                scale *= rate;
                *s *= scale;
            }
        }
        4 => {
            let mult = at(&BEX_MODE4_MULTIPLIER, v[0]);
            let (a, b, c) = (0.7079468 * mult, 0.5011902 * mult, 0.3548279 * mult);
            for s in &mut channel.spectra[a_bin..b_bin] {
                *s *= a;
            }
            for s in &mut channel.spectra[b_bin..c_bin] {
                *s *= b;
            }
            for s in &mut channel.spectra[c_bin..total_bins] {
                *s *= c;
            }
        }
        _ => {}
    }
}

/// The inverse MDCT of the stream's frame size, with its tables.
pub(crate) struct Imdct {
    bits: u32,
    sin: Vec<Vec<f64>>,
    cos: Vec<Vec<f64>>,
    shuffle: Vec<usize>,
    window: Vec<f64>,
}

impl Imdct {
    pub(crate) fn new(bits: u32) -> Imdct {
        let size = 1usize << bits;
        let (mut sin, mut cos) = (Vec::new(), Vec::new());
        for b in 0..=bits {
            let n = 1usize << b;
            let angle = |i: usize| PI * (4 * i + 1) as f64 / (4 * n) as f64;
            sin.push((0..n).map(|i| angle(i).sin()).collect());
            cos.push((0..n).map(|i| angle(i).cos()).collect());
        }
        let shuffle = (0..size)
            .map(|i| ((i ^ (i / 2)) as u32).reverse_bits() as usize >> (32 - bits))
            .collect();
        // The analysis window, from which the synthesis window is derived.
        let mdct: Vec<f64> = (0..size)
            .map(|i| ((((i as f64 + 0.5) / size as f64 - 0.5) * PI).sin() + 1.0) * 0.5)
            .collect();
        let window = (0..size)
            .map(|i| {
                let other = mdct[size - 1 - i];
                mdct[i] / (other * other + mdct[i] * mdct[i])
            })
            .collect();
        Imdct {
            bits,
            sin,
            cos,
            shuffle,
            window,
        }
    }

    pub(crate) fn run(
        &self,
        input: &[f64; 256],
        output: &mut [f64; 256],
        previous: &mut [f64; 256],
        size: usize,
    ) {
        let half = size / 2;
        let mut dct = [0.0f64; 256];
        self.dct4(input, &mut dct);
        let w = &self.window;
        for i in 0..half {
            output[i] = w[i] * dct[i + half] + previous[i];
            output[i + half] = w[i + half] * -dct[size - 1 - i] - previous[i + half];
            previous[i] = w[size - 1 - i] * -dct[half - i - 1];
            previous[i + half] = w[half - i - 1] * dct[i];
        }
    }

    fn dct4(&self, input: &[f64; 256], output: &mut [f64; 256]) {
        let bits = self.bits as usize;
        let size = 1usize << bits;
        let last = size - 1;
        let half = size / 2;
        let mut t = [0.0f64; 256];
        let (sin, cos) = (&self.sin[bits], &self.cos[bits]);
        for i in 0..half {
            let i2 = i * 2;
            let (a, b) = (input[i2], input[last - i2]);
            t[i2] = a * cos[i] + b * sin[i];
            t[i2 + 1] = a * sin[i] - b * cos[i];
        }
        let stages = bits - 1;
        for stage in 0..stages {
            let blocks = 1usize << stage;
            let block_size_bits = stages - stage;
            let block_half_bits = block_size_bits - 1;
            let block_size = 1usize << block_size_bits;
            let block_half = 1usize << block_half_bits;
            let (sin, cos) = (&self.sin[block_half_bits], &self.cos[block_half_bits]);
            for block in 0..blocks {
                for i in 0..block_half {
                    let front = (block * block_size + i) * 2;
                    let back = front + block_size;
                    let a = t[front] - t[back];
                    let b = t[front + 1] - t[back + 1];
                    t[front] += t[back];
                    t[front + 1] += t[back + 1];
                    t[back] = a * cos[i] + b * sin[i];
                    t[back + 1] = a * sin[i] - b * cos[i];
                }
            }
        }
        for i in 0..size {
            output[i] = t[self.shuffle[i]];
        }
    }
}
