//! Reading a frame's blocks: band and gradient parameters, scale factors, the bit allocation they give, and the
//! quantised spectra. Ported from LibAtrac9's `unpack.c`, `scale_factors.c` and `bit_allocation.c` (MIT,
//! Copyright (c) 2018 Alex Barney).
// The loops index several arrays by the same unit, as the C code does.
#![allow(clippy::needless_range_loop)]
use crate::bits::Bits;
use crate::huffman::codebooks;
use crate::tables::*;
use crate::{Config, Error};
use std::sync::OnceLock;

/// A block's parameters, shared by its channels. Fields a frame does not send keep the last frame's values.
#[derive(Debug, Clone)]
pub(crate) struct Params {
    pub kind: BlockType,
    pub first_in_superframe: bool,
    pub reuse_band_params: bool,
    pub band_count: i32,
    pub stereo_band: i32,
    pub extension_band: i32,
    pub quantization_unit_count: usize,
    pub stereo_quantization_unit: usize,
    pub extension_unit: usize,
    pub quantization_units_prev: usize,
    /// 48 entries where the C library has 31: a stream may name gradient units up to 47 (see `create_gradient`).
    pub gradient: [i32; 48],
    pub gradient_mode: i32,
    pub gradient_start_unit: i32,
    pub gradient_start_value: i32,
    pub gradient_end_unit: i32,
    pub gradient_end_value: i32,
    pub gradient_boundary: usize,
    pub primary_channel_index: usize,
    pub has_joint_stereo_signs: bool,
    pub joint_stereo_signs: [i32; 30],
    pub band_extension_enabled: bool,
    pub has_extension_data: bool,
    pub bex_data_length: usize,
    pub bex_mode: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct Channel {
    pub index: usize,
    pub imdct_previous: [f64; 256],
    pub pcm: [f64; 256],
    pub spectra: [f64; 256],
    pub coded_quant_units: usize,
    pub scale_factor_coding_mode: i32,
    pub scale_factors: [i32; 31],
    pub scale_factors_prev: [i32; 31],
    pub precisions: [i32; 30],
    pub precisions_fine: [i32; 30],
    pub precision_mask: [i32; 30],
    pub codebook_set: [usize; 30],
    pub quantized_spectra: [i32; 256],
    pub quantized_spectra_fine: [i32; 256],
    pub bex_mode: usize,
    pub bex_value_count: usize,
    pub bex_values: [i32; 4],
    pub rng: Option<crate::dsp::Rng>,
}

impl Channel {
    fn new(index: usize) -> Channel {
        Channel {
            index,
            imdct_previous: [0.0; 256],
            pcm: [0.0; 256],
            spectra: [0.0; 256],
            coded_quant_units: 0,
            scale_factor_coding_mode: 0,
            scale_factors: [0; 31],
            scale_factors_prev: [0; 31],
            precisions: [0; 30],
            precisions_fine: [0; 30],
            precision_mask: [0; 30],
            codebook_set: [0; 30],
            quantized_spectra: [0; 256],
            quantized_spectra_fine: [0; 256],
            bex_mode: 0,
            bex_value_count: 0,
            bex_values: [0; 4],
            rng: None,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub params: Params,
    pub channels: Vec<Channel>,
}

impl Block {
    pub(crate) fn new(kind: BlockType) -> Block {
        Block {
            params: Params {
                kind,
                first_in_superframe: false,
                reuse_band_params: false,
                band_count: 0,
                stereo_band: 0,
                extension_band: 0,
                quantization_unit_count: 0,
                stereo_quantization_unit: 0,
                extension_unit: 0,
                quantization_units_prev: 0,
                gradient: [0; 48],
                gradient_mode: 0,
                gradient_start_unit: 0,
                gradient_start_value: 0,
                gradient_end_unit: 0,
                gradient_end_value: 0,
                gradient_boundary: 0,
                primary_channel_index: 0,
                has_joint_stereo_signs: false,
                joint_stereo_signs: [0; 30],
                band_extension_enabled: false,
                has_extension_data: false,
                bex_data_length: 0,
                bex_mode: 0,
            },
            channels: (0..kind.channels()).map(Channel::new).collect(),
        }
    }

    /// `UnpackBlock`.
    pub(crate) fn unpack(&mut self, config: &Config, br: &mut Bits) -> Result<(), Error> {
        let p = &mut self.params;
        p.first_in_superframe = br.read(1) == 0;
        p.reuse_band_params = br.read(1) != 0;
        if p.first_in_superframe && p.reuse_band_params && p.kind != BlockType::Lfe {
            return Err(Error::ReuseBandParamsInvalid);
        }
        if p.kind == BlockType::Lfe {
            self.unpack_lfe(br);
        } else {
            self.unpack_standard(config, br)?;
        }
        br.align(8);
        Ok(())
    }

    fn unpack_standard(&mut self, config: &Config, br: &mut Bits) -> Result<(), Error> {
        let p = &mut self.params;
        if !p.reuse_band_params {
            read_band_params(p, config, br)?;
        }
        read_gradient_params(p, br)?;
        create_gradient(p);
        read_stereo_params(p, br);
        read_extension_params(p, &mut self.channels, br)?;
        for i in 0..self.channels.len() {
            let (first, rest) = self.channels.split_at_mut(i);
            let channel = &mut rest[0];
            let channel0_sf = first.first().map(|c| c.scale_factors);
            let p = &self.params;
            channel.coded_quant_units = if p.primary_channel_index == channel.index {
                p.quantization_unit_count
            } else {
                p.stereo_quantization_unit
            };
            read_scale_factors(channel, p, channel0_sf.as_ref(), br)?;
            calculate_mask(channel, p);
            calculate_precisions(channel, p)?;
            calculate_spectrum_codebook_index(channel, config);
            read_spectra(channel, config, br);
            read_spectra_fine(channel, br);
        }
        let p = &mut self.params;
        p.quantization_units_prev = if p.band_extension_enabled {
            p.extension_unit
        } else {
            p.quantization_unit_count
        };
        Ok(())
    }

    fn unpack_lfe(&mut self, br: &mut Bits) {
        let p = &mut self.params;
        p.quantization_unit_count = 2;
        let channel = &mut self.channels[0];
        channel.scale_factors = [0; 31];
        for sf in &mut channel.scale_factors[..2] {
            *sf = br.read(5);
        }
        let precision = if p.reuse_band_params { 8 } else { 4 };
        for i in 0..2 {
            channel.precisions[i] = precision;
            channel.precisions_fine[i] = 0;
        }
        channel.coded_quant_units = 2;
        channel.quantized_spectra = [0; 256];
        for i in 0..2 {
            if channel.precisions[i] <= 0 {
                continue;
            }
            let bits = (channel.precisions[i] + 1) as u32;
            for j in QUANT_UNIT_TO_COEFF_INDEX[i]..QUANT_UNIT_TO_COEFF_INDEX[i + 1] {
                channel.quantized_spectra[j] = br.read_signed(bits);
            }
        }
    }
}

fn read_band_params(p: &mut Params, config: &Config, br: &mut Bits) -> Result<(), Error> {
    let high = usize::from(config.high_sample_rate);
    let min_band_count = MIN_BAND_COUNT[high];
    let max_extension_band = MAX_EXTENSION_BAND[high];
    p.band_count = br.read(4) + min_band_count;
    // The C library reads the table before it checks the count; past the table no count is valid.
    let Some(&units) = BAND_TO_QUANT_UNIT_COUNT.get(p.band_count as usize) else {
        return Err(Error::BandParamsInvalid);
    };
    p.quantization_unit_count = units as usize;
    if p.band_count > MAX_BAND_COUNT[config.sample_rate_index] {
        return Err(Error::BandParamsInvalid);
    }
    if p.kind == BlockType::Stereo {
        p.stereo_band = br.read(4) + min_band_count;
        let Some(&units) = BAND_TO_QUANT_UNIT_COUNT.get(p.stereo_band as usize) else {
            return Err(Error::BandParamsInvalid);
        };
        p.stereo_quantization_unit = units as usize;
    } else {
        p.stereo_band = p.band_count;
    }
    if p.stereo_band > p.band_count {
        return Err(Error::BandParamsInvalid);
    }
    p.band_extension_enabled = br.read(1) != 0;
    if p.band_extension_enabled {
        p.extension_band = br.read(4) + min_band_count;
        if p.extension_band < p.band_count || p.extension_band > max_extension_band {
            return Err(Error::BandParamsInvalid);
        }
        p.extension_unit = BAND_TO_QUANT_UNIT_COUNT[p.extension_band as usize] as usize;
    } else {
        p.extension_band = p.band_count;
        p.extension_unit = p.quantization_unit_count;
    }
    Ok(())
}

fn read_gradient_params(p: &mut Params, br: &mut Bits) -> Result<(), Error> {
    p.gradient_mode = br.read(2);
    if p.gradient_mode > 0 {
        p.gradient_end_unit = 31;
        p.gradient_end_value = 31;
        p.gradient_start_unit = br.read(5);
        p.gradient_start_value = br.read(5);
    } else {
        p.gradient_start_unit = br.read(6);
        p.gradient_end_unit = br.read(6) + 1;
        p.gradient_start_value = br.read(5);
        p.gradient_end_value = br.read(5);
    }
    p.gradient_boundary = br.read(4) as usize;
    if p.gradient_boundary > p.quantization_unit_count {
        return Err(Error::GradientBoundaryInvalid);
    }
    if !(0..48).contains(&p.gradient_start_unit) {
        return Err(Error::GradientStartUnitOutOfBounds);
    }
    if !(0..48).contains(&p.gradient_end_unit) {
        return Err(Error::GradientEndUnitOutOfBounds);
    }
    if p.gradient_start_unit > p.gradient_end_unit {
        return Err(Error::GradientEndUnitInvalid);
    }
    if !(0..32).contains(&p.gradient_start_value) {
        return Err(Error::GradientStartValueOutOfBounds);
    }
    if !(0..32).contains(&p.gradient_end_value) {
        return Err(Error::GradientEndValueOutOfBounds);
    }
    Ok(())
}

fn gradient_curves() -> &'static [[i32; 48]; 48] {
    static CURVES: OnceLock<[[i32; 48]; 48]> = OnceLock::new();
    CURVES.get_or_init(|| {
        let mut curves = [[0; 48]; 48];
        for length in 1..=48 {
            for i in 0..length {
                curves[length - 1][i] = BASE_CURVE[i * 48 / length];
            }
        }
        curves
    })
}

/// `CreateGradient`. The C library writes `Gradient[i]` for `i` up to the end unit (at most 47) into an array of
/// 31, over the fields that follow it; the encoders' streams keep the end unit within 31 (the reference files
/// decode the same), and here the array is long enough instead.
fn create_gradient(p: &mut Params) {
    let value_count = p.gradient_end_value - p.gradient_start_value;
    let unit_count = p.gradient_end_unit - p.gradient_start_unit;
    let end_unit = p.gradient_end_unit as usize;
    for g in &mut p.gradient[..end_unit] {
        *g = p.gradient_start_value;
    }
    for i in end_unit..=p.quantization_unit_count {
        p.gradient[i] = p.gradient_end_value;
    }
    if unit_count <= 0 || value_count == 0 {
        return;
    }
    let curve = &gradient_curves()[unit_count as usize - 1];
    let (start, end) = (p.gradient_start_unit as usize, end_unit);
    if value_count < 0 {
        let scale = f64::from(-value_count - 1) / 31.0;
        let base = p.gradient_start_value - 1;
        for i in start..end {
            p.gradient[i] = base - (f64::from(curve[i - start]) * scale) as i32;
        }
    } else {
        let scale = f64::from(value_count - 1) / 31.0;
        let base = p.gradient_start_value + 1;
        for i in start..end {
            p.gradient[i] = base + (f64::from(curve[i - start]) * scale) as i32;
        }
    }
}

fn read_stereo_params(p: &mut Params, br: &mut Bits) {
    if p.kind != BlockType::Stereo {
        return;
    }
    p.primary_channel_index = br.read(1) as usize;
    p.has_joint_stereo_signs = br.read(1) != 0;
    if p.has_joint_stereo_signs {
        for i in p.stereo_quantization_unit..p.quantization_unit_count {
            p.joint_stereo_signs[i] = br.read(1);
        }
    } else {
        p.joint_stereo_signs = [0; 30];
    }
}

fn bex_read_header(channel: &mut Channel, br: &mut Bits, bex_band: usize) {
    let mode = br.read(2) as usize;
    channel.bex_mode = if bex_band > 2 { mode } else { 4 };
    channel.bex_value_count = BEX_ENCODED_VALUE_COUNTS[channel.bex_mode][bex_band];
}

fn bex_read_data(channel: &mut Channel, br: &mut Bits, bex_band: usize) {
    for i in 0..channel.bex_value_count {
        channel.bex_values[i] = br.read(BEX_DATA_LENGTHS[channel.bex_mode][bex_band][i]);
    }
}

fn bex_band(p: &Params) -> Result<usize, Error> {
    p.quantization_unit_count
        .checked_sub(13)
        .and_then(|i| BEX_GROUP_INFO.get(i))
        .map(|g| g.2)
        .ok_or(Error::BandParamsInvalid)
}

fn read_extension_params(
    p: &mut Params,
    channels: &mut [Channel],
    br: &mut Bits,
) -> Result<(), Error> {
    let mut band = 0;
    if p.band_extension_enabled {
        band = bex_band(p)?;
        if p.kind == BlockType::Stereo {
            bex_read_header(&mut channels[1], br, band);
        } else {
            br.skip(1);
        }
    }
    p.has_extension_data = br.read(1) != 0;
    if !p.has_extension_data {
        return Ok(());
    }
    if !p.band_extension_enabled {
        p.bex_mode = br.read(2);
        p.bex_data_length = br.read(5) as usize;
        br.skip(p.bex_data_length);
        return Ok(());
    }
    bex_read_header(&mut channels[0], br, band);
    p.bex_data_length = br.read(5) as usize;
    if p.bex_data_length == 0 {
        return Ok(());
    }
    let end = br.position + p.bex_data_length;
    bex_read_data(&mut channels[0], br, band);
    if p.kind == BlockType::Stereo {
        bex_read_data(&mut channels[1], br, band);
    }
    if br.position > end {
        return Err(Error::ExtensionDataInvalid);
    }
    Ok(())
}

/// `ReadScaleFactors`. `channel0` holds the first channel's scale factors when `channel` is the second.
fn read_scale_factors(
    channel: &mut Channel,
    p: &Params,
    channel0: Option<&[i32; 31]>,
    br: &mut Bits,
) -> Result<(), Error> {
    channel.scale_factors = [0; 31];
    channel.scale_factor_coding_mode = br.read(2);
    let prev = channel.scale_factors_prev;
    let mode = channel.scale_factor_coding_mode;
    match (channel.index, channel0) {
        (0, _) | (_, None) => match mode {
            0 => read_vlc_delta_offset(channel, p, br),
            1 => read_clc_offset(channel, p, br),
            _ if p.first_in_superframe => return Err(Error::ScaleFactorModeInvalid),
            2 => read_vlc_distance_to_baseline(channel, p, br, &prev, p.quantization_units_prev),
            _ => read_vlc_delta_offset_with_baseline(
                channel,
                p,
                br,
                &prev,
                p.quantization_units_prev,
            ),
        },
        (_, Some(base)) => match mode {
            0 => read_vlc_delta_offset(channel, p, br),
            1 => read_vlc_distance_to_baseline(channel, p, br, base, p.extension_unit),
            2 => read_vlc_delta_offset_with_baseline(channel, p, br, base, p.extension_unit),
            _ if p.first_in_superframe => return Err(Error::ScaleFactorModeInvalid),
            _ => read_vlc_distance_to_baseline(channel, p, br, &prev, p.quantization_units_prev),
        },
    }
    if channel.scale_factors[..p.extension_unit]
        .iter()
        .any(|&sf| !(0..=31).contains(&sf))
    {
        return Err(Error::ScaleFactorOutOfBounds);
    }
    channel.scale_factors_prev = channel.scale_factors;
    Ok(())
}

fn read_clc_offset(channel: &mut Channel, p: &Params, br: &mut Bits) {
    let bit_length = (br.read(2) + 2) as u32;
    let base = if bit_length < 5 { br.read(5) } else { 0 };
    for sf in &mut channel.scale_factors[..p.extension_unit] {
        *sf = br.read(bit_length) + base;
    }
}

fn read_vlc_delta_offset(channel: &mut Channel, p: &Params, br: &mut Bits) {
    let weights = &SCALE_FACTOR_WEIGHTS[br.read(3) as usize];
    let base = br.read(5);
    let bit_length = br.read(2) + 3;
    let codebook = codebooks().scale_factors_unsigned[bit_length as usize]
        .as_ref()
        .expect("books 3 to 6 exist");
    let sf = &mut channel.scale_factors;
    sf[0] = br.read(bit_length as u32);
    for i in 1..p.extension_unit {
        let delta = codebook.read(br, false);
        sf[i] = (sf[i - 1] + delta) & (i32::from(codebook.book.value_max) - 1);
    }
    for i in 0..p.extension_unit {
        sf[i] += base - weights[i];
    }
}

fn read_vlc_distance_to_baseline(
    channel: &mut Channel,
    p: &Params,
    br: &mut Bits,
    baseline: &[i32; 31],
    baseline_length: usize,
) {
    let bit_length = br.read(2) + 2;
    let codebook = codebooks().scale_factors_signed[bit_length as usize]
        .as_ref()
        .expect("books 2 to 5 exist");
    let units = p.extension_unit.min(baseline_length);
    let sf = &mut channel.scale_factors;
    for i in 0..units {
        let distance = codebook.read(br, true);
        sf[i] = (baseline[i] + distance) & 31;
    }
    for s in &mut sf[units..p.extension_unit] {
        *s = br.read(5);
    }
}

fn read_vlc_delta_offset_with_baseline(
    channel: &mut Channel,
    p: &Params,
    br: &mut Bits,
    baseline: &[i32; 31],
    baseline_length: usize,
) {
    let base = br.read_offset_binary(5);
    let bit_length = br.read(2) + 1;
    let codebook = codebooks().scale_factors_unsigned[bit_length as usize]
        .as_ref()
        .expect("books 1 to 4 exist");
    let units = p.extension_unit.min(baseline_length);
    let sf = &mut channel.scale_factors;
    sf[0] = br.read(bit_length as u32);
    for i in 1..units {
        let delta = codebook.read(br, false);
        sf[i] = (sf[i - 1] + delta) & (i32::from(codebook.book.value_max) - 1);
    }
    for i in 0..units {
        sf[i] += base + baseline[i];
    }
    for s in &mut sf[units..p.extension_unit] {
        *s = br.read(5);
    }
}

fn calculate_mask(channel: &mut Channel, p: &Params) {
    channel.precision_mask = [0; 30];
    for i in 1..p.quantization_unit_count {
        let delta = channel.scale_factors[i] - channel.scale_factors[i - 1];
        if delta > 1 {
            channel.precision_mask[i] += (delta - 1).min(5);
        } else if delta < -1 {
            channel.precision_mask[i - 1] += (-delta - 1).min(5);
        }
    }
}

/// `CalculatePrecisions`, refusing a precision past the fine step table on a unit the channel codes (a scale factor
/// of 31 over a gradient of 0 at a boundary unit reaches 32), which the C library would read past.
fn calculate_precisions(channel: &mut Channel, p: &Params) -> Result<(), Error> {
    let units = p.quantization_unit_count;
    for i in 0..units {
        if p.gradient_mode != 0 {
            let mut v = channel.scale_factors[i] + channel.precision_mask[i] - p.gradient[i];
            if v > 0 {
                v = match p.gradient_mode {
                    1 => v / 2,
                    2 => 3 * v / 8,
                    _ => v / 4,
                };
            }
            channel.precisions[i] = v;
        } else {
            channel.precisions[i] = channel.scale_factors[i] - p.gradient[i];
        }
    }
    for v in &mut channel.precisions[..units] {
        *v = (*v).max(1);
    }
    for v in &mut channel.precisions[..p.gradient_boundary] {
        *v += 1;
    }
    for i in 0..units {
        channel.precisions_fine[i] = 0;
        if channel.precisions[i] > 15 {
            channel.precisions_fine[i] = channel.precisions[i] - 15;
            channel.precisions[i] = 15;
        }
        // Units past those the channel codes are never dequantised, so whatever they come to is left alone.
        if i < channel.coded_quant_units
            && channel.precisions_fine[i] as usize >= QUANTIZER_FINE_STEP_SIZE.len()
        {
            return Err(Error::PrecisionOutOfBounds);
        }
    }
    Ok(())
}

fn calculate_spectrum_codebook_index(channel: &mut Channel, config: &Config) {
    channel.codebook_set = [0; 30];
    let units = channel.coded_quant_units;
    if units <= 1 || config.high_sample_rate {
        return;
    }
    // The unit past the last counts as a copy of the last, so that the last needs no special case.
    let mut sf = channel.scale_factors;
    sf[units] = sf[units - 1];
    let mut avg = 0;
    if units > 12 {
        avg = (sf[..12].iter().sum::<i32>() + 6) / 12;
    }
    for i in 8..units {
        let (prev, next) = (sf[i - 1], sf[i + 1]);
        if sf[i] - prev.min(next) >= 3 || sf[i] - prev + sf[i] - next >= 3 {
            channel.codebook_set[i] = 1;
        }
    }
    for i in 12..units {
        if channel.codebook_set[i] == 0 {
            let min = sf[i - 1].min(sf[i + 1]);
            let wide = i32::from(QUANT_UNIT_TO_COEFF_COUNT[i] == 16);
            if sf[i] - min >= 2 && sf[i] >= avg - wide {
                channel.codebook_set[i] = 1;
            }
        }
    }
}

fn read_spectra(channel: &mut Channel, config: &Config, br: &mut Bits) {
    let mut values = [0i32; 16];
    channel.quantized_spectra = [0; 256];
    let max_huff_precision = MAX_HUFF_PRECISION[usize::from(config.high_sample_rate)];
    for i in 0..channel.coded_quant_units {
        let count = QUANT_UNIT_TO_COEFF_COUNT[i];
        let precision = channel.precisions[i] + 1;
        let start = QUANT_UNIT_TO_COEFF_INDEX[i];
        if precision <= max_huff_precision {
            let codebook = codebooks().spectrum[channel.codebook_set[i]][precision as usize]
                [QUANT_UNIT_TO_CODEBOOK_INDEX[i]]
                .as_ref()
                .expect("a codebook for every precision the allocation gives");
            let groups = count >> codebook.book.value_count_power;
            for v in &mut values[..groups] {
                *v = codebook.read(br, false);
            }
            codebook.spread(&mut channel.quantized_spectra, start, count, &values);
        } else {
            for j in start..QUANT_UNIT_TO_COEFF_INDEX[i + 1] {
                channel.quantized_spectra[j] = br.read_signed(precision as u32);
            }
        }
    }
}

fn read_spectra_fine(channel: &mut Channel, br: &mut Bits) {
    channel.quantized_spectra_fine = [0; 256];
    for i in 0..channel.coded_quant_units {
        if channel.precisions_fine[i] > 0 {
            let bits = (channel.precisions_fine[i] + 1) as u32;
            for j in QUANT_UNIT_TO_COEFF_INDEX[i]..QUANT_UNIT_TO_COEFF_INDEX[i + 1] {
                channel.quantized_spectra_fine[j] = br.read_signed(bits);
            }
        }
    }
}
