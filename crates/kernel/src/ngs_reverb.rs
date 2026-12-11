//! The reverb bus: an algorithmic reverb of our own, driven by the parameters the game gives it.
//!
//! The parameters are those of I3DL2 (levels in millibels, times in seconds). A few early reflections come
//! `reflections_delay` after the sound; the late tail starts `reverb_delay` after them and dies away by 60 dB in
//! `decay` seconds (`decay * hf_ratio` above `hf_reference`). The tail is a feedback delay network of eight lines.
//! The density, the reflection patterns and the low frequency settings of the block are not used.

/// The first word of the reverb module's parameter block.
pub(crate) const PARAMS_ID: u32 = 0x0101_5ce7;
/// The words of the block: the descriptor (id, size) and seventeen values.
pub(crate) const PARAMS_WORDS: usize = 19;

/// Delays of the network's lines, in samples at 48 kHz: no two share a factor worth hearing.
const LINES: [usize; 8] = [1433, 1601, 1867, 2053, 2251, 2399, 2617, 2797];
/// The two all-passes that smear the sound before it enters the network, in samples at 48 kHz.
const SMEARS: [usize; 2] = [241, 83];
/// The early reflections after the first, in seconds, for the left and the right.
const EARLY: [[f32; 6]; 2] = [
    [0.0, 0.0043, 0.0097, 0.0151, 0.0217, 0.0299],
    [0.0, 0.0051, 0.0089, 0.0167, 0.0231, 0.0283],
];
/// Their strengths: the squares add up to one, so together they carry the level asked for.
const EARLY_GAINS: [f32; 6] = [0.62, -0.50, 0.40, 0.33, -0.25, 0.1752];
const MAX_REFLECTIONS_DELAY: f32 = 0.3;
const MAX_REVERB_DELAY: f32 = 0.1;

/// The parameters, held to ranges the filters stay stable in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Settings {
    /// Gain of the whole effect at low frequencies, and what is left of it above `hf_reference`.
    room: f32,
    room_hf: f32,
    decay: f32,
    hf_ratio: f32,
    reflections: f32,
    reflections_delay: f32,
    reverb: f32,
    reverb_delay: f32,
    diffusion: f32,
    hf_reference: f32,
    dry: f32,
}

impl Settings {
    /// The settings in the module's parameter block, or none if it is not a reverb's.
    pub(crate) fn from_words(words: &[u32; PARAMS_WORDS]) -> Option<Settings> {
        if words[0] != PARAMS_ID {
            return None;
        }
        let value = |at: usize, low: f32, high: f32| {
            let v = f32::from_bits(words[at]);
            if v.is_nan() {
                low
            } else {
                v.clamp(low, high)
            }
        };
        // Millibels to a gain; the bottom of the scale is silence.
        let level = |at: usize| {
            let mb = value(at, -10000.0, 2000.0);
            if mb <= -10000.0 {
                0.0
            } else {
                10.0f32.powf(mb / 2000.0)
            }
        };
        Some(Settings {
            room: level(2),
            room_hf: level(3).min(1.0),
            decay: value(4, 0.1, 20.0),
            hf_ratio: value(5, 0.1, 2.0),
            reflections: level(6),
            reflections_delay: value(7, 0.0, MAX_REFLECTIONS_DELAY),
            reverb: level(8),
            reverb_delay: value(9, 0.0, MAX_REVERB_DELAY),
            diffusion: value(10, 0.0, 100.0) / 100.0,
            hf_reference: value(12, 20.0, 20000.0),
            dry: level(18).min(1.0),
        })
    }
}

/// A ring of past samples.
#[derive(Debug)]
struct Delay {
    ring: Vec<f32>,
    at: usize,
}

impl Delay {
    fn new(length: usize) -> Delay {
        Delay {
            ring: vec![0.0; length.max(1)],
            at: 0,
        }
    }

    /// The sample pushed `ago` pushes before the next one; `ago` from 1 to the length.
    fn back(&self, ago: usize) -> f32 {
        let n = self.ring.len();
        self.ring[(self.at + n - ago.clamp(1, n)) % n]
    }

    fn push(&mut self, sample: f32) {
        self.ring[self.at] = sample;
        self.at = (self.at + 1) % self.ring.len();
    }
}

/// The memory of one reverb bus: what it has heard and what is still ringing.
#[derive(Debug)]
pub(crate) struct Reverb {
    rate: u32,
    /// The input, left and right, as far back as the longest delay reaches.
    heard: [Delay; 2],
    /// The low-pass that splits the input at the high frequency reference.
    input_low: [f32; 2],
    smears: [Delay; 2],
    lines: [Delay; 8],
    /// Per line, the low-pass in its feedback that lets highs die sooner.
    line_low: [f32; 8],
}

impl Reverb {
    pub(crate) fn new(rate: u32) -> Reverb {
        let rate = rate.clamp(8000, 192_000);
        let scaled = |at_48k: usize| at_48k * rate as usize / 48_000;
        let longest = MAX_REFLECTIONS_DELAY + MAX_REVERB_DELAY + 0.05;
        let heard = (longest * rate as f32) as usize;
        Reverb {
            rate,
            heard: [Delay::new(heard), Delay::new(heard)],
            input_low: [0.0; 2],
            smears: SMEARS.map(|n| Delay::new(scaled(n))),
            lines: LINES.map(|n| Delay::new(scaled(n))),
            line_low: [0.0; 8],
        }
    }

    /// One grain: `input` in, the reverberation of it and of what came before out.
    pub(crate) fn process(&mut self, s: &Settings, input: &[[f32; 2]]) -> Vec<[f32; 2]> {
        let rate = self.rate as f32;
        let samples = |seconds: f32| (seconds * rate) as usize;
        let split = 1.0 - (-std::f32::consts::TAU * s.hf_reference.min(rate / 2.0) / rate).exp();
        // What each line keeps per pass, at low and at high frequencies, to fall 60 dB in the decay time.
        let keep = |length: usize, decay: f32| 10.0f32.powf(-3.0 * length as f32 / (decay * rate));
        let kept: [(f32, f32); 8] = std::array::from_fn(|i| {
            let n = self.lines[i].ring.len();
            (keep(n, s.decay), keep(n, s.decay * s.hf_ratio))
        });
        // The network rings longer the longer the decay: scaled so the whole tail carries the energy of what went
        // in, times the level.
        let average = self.lines.iter().map(|l| l.ring.len()).sum::<usize>() / 8;
        let late = s.room * s.reverb * (2.0 * (1.0 - keep(average, s.decay).powi(2))).sqrt();
        let early = s.room * s.reflections;
        let early_taps: [[usize; 6]; 2] =
            EARLY.map(|side| side.map(|t| samples(s.reflections_delay + t) + 1));
        let smear = 0.7 * s.diffusion;
        // The sound takes a while through the network (and through the all-passes, when they only delay): it enters
        // that much sooner. The tail cannot start sooner than that, 30 ms, however short the delay asked for.
        let mut latency = self.lines.iter().map(|l| l.ring.len()).min().unwrap_or(0);
        if smear == 0.0 {
            latency += self.smears.iter().map(|l| l.ring.len()).sum::<usize>();
        }
        let late_tap = samples(s.reflections_delay + s.reverb_delay).saturating_sub(latency) + 1;

        input
            .iter()
            .map(|dry| {
                // A patch's gains are the guest's: what is no number would ring in the lines for good.
                let dry = dry.map(|v| {
                    if v.is_finite() {
                        v.clamp(-16.0, 16.0)
                    } else {
                        0.0
                    }
                });
                for c in 0..2 {
                    self.input_low[c] += split * (dry[c] - self.input_low[c]);
                    let low = self.input_low[c];
                    self.heard[c].push(low + s.room_hf * (dry[c] - low));
                }
                let mut out = [0.0f32; 2];
                for (c, (out, taps)) in out.iter_mut().zip(&early_taps).enumerate() {
                    let sum: f32 = taps
                        .iter()
                        .zip(EARLY_GAINS)
                        .map(|(&t, g)| g * self.heard[c].back(t))
                        .sum();
                    *out = early * sum + s.dry * dry[c];
                }
                let mut x = (self.heard[0].back(late_tap) + self.heard[1].back(late_tap)) * 0.5;
                for line in &mut self.smears {
                    let delayed = line.back(line.ring.len());
                    let fed = x + smear * delayed;
                    line.push(fed);
                    x = delayed - smear * fed;
                }
                let ringing: [f32; 8] = std::array::from_fn(|i| {
                    let line = &self.lines[i];
                    line.back(line.ring.len())
                });
                // Every line feeds every other (a Householder reflection, which keeps the energy). The sound
                // enters all of them alike, sqrt(2) for the two outputs' worth over sqrt(8) lines.
                let shared = ringing.iter().sum::<f32>() / 4.0;
                for (i, line) in self.lines.iter_mut().enumerate() {
                    let sign = if i % 3 == 0 { -1.0 } else { 1.0 };
                    let back = ringing[i] - shared;
                    self.line_low[i] += split * (back - self.line_low[i]);
                    let (low_keep, high_keep) = kept[i];
                    let damped = high_keep * back + (low_keep - high_keep) * self.line_low[i];
                    line.push(damped + sign * x * 0.5);
                }
                // Even lines to the left, odd to the right, with signs that keep the two apart.
                let left = ringing[0] - ringing[2] + ringing[4] - ringing[6];
                let right = ringing[1] + ringing[3] - ringing[5] - ringing[7];
                out[0] += late * left;
                out[1] += late * right;
                out
            })
            .collect()
    }
}
