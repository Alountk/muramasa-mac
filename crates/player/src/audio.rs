//! The game's sound on the host: the buffers the game outputs (`kernel::AudioBlock`) are converted to the host
//! device's rate as interleaved stereo floats, queued per port, and mixed in the device's callback.
//!
//! The emulator runs on the game's virtual clock, held to the wall clock (the player paces it whenever audio is
//! handed over), so each queue stays short and the ports' queues stay in step: what two ports output at the same
//! virtual time plays at the same time. When the clock is not held (the game stalls, or runs unpaced), each queue is
//! held between two bounds: what was queued before a batch is cut to `MAX_QUEUED` (oldest frames first; a single
//! batch longer than that, a port buffer of up to a second, is kept whole, as the game waits that long for it), and an
//! empty queue plays silence. A queue starts playing only once it holds `LEAD` seconds, and after running dry it
//! waits for that much again: the emulator stalls for tens of milliseconds at times (loading a scene), and the lead
//! carries the sound over the stall instead of cutting it each time.
use crate::menu::FULL_VOLUME;
use cpal::traits::{DeviceTrait, StreamTrait};
use kernel::AudioBlock;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

/// The most audio kept queued ahead of a new batch, in seconds: what the sound may lag the picture, beyond the
/// length of the batch itself.
const MAX_QUEUED: f32 = 0.2;

/// What a queue holds before it starts playing, in seconds: the longest stall it bridges, and how much the sound lags
/// the picture.
pub const LEAD: f32 = 0.1;

/// Converts the game's blocks to stereo floats at one rate, by linear interpolation. Its position between two input
/// frames carries over from one block to the next, so consecutive blocks join without a click.
#[derive(Debug)]
pub struct Converter {
    rate: u32,
    /// The last input frame of the previous block, and where the next output frame falls after it (in input frames;
    /// below 1 it lies between that frame and the first of the next block).
    last: [f32; 2],
    phase: f64,
    started: bool,
    /// The input rate of the last block: a block at another rate starts the conversion afresh.
    freq: u32,
}

impl Converter {
    pub fn new(rate: u32) -> Converter {
        Converter {
            rate,
            last: [0.0; 2],
            phase: 0.0,
            started: false,
            freq: 0,
        }
    }

    /// Appends `block` to `out` as interleaved left/right frames at the converter's rate.
    pub fn convert(&mut self, block: &AudioBlock, out: &mut Vec<f32>) {
        let channels = usize::from(block.channels.max(1));
        let frames: Vec<[f32; 2]> = block
            .samples
            .chunks_exact(channels)
            .map(|f| {
                let left = f32::from(f[0]) / 32768.0;
                let right = f32::from(f[channels - 1]) / 32768.0;
                [left, right]
            })
            .collect();
        if frames.is_empty() {
            return;
        }
        if block.freq != self.freq {
            self.started = false;
            self.freq = block.freq;
        }
        if !self.started {
            // The first frame is played as it is, not faded in from silence.
            self.last = frames[0];
            self.phase = 1.0;
            self.started = true;
        }
        let step = f64::from(block.freq) / f64::from(self.rate);
        // Input frame `k` of the block is at position `k + 1` after `last`, which is position 0.
        let at = |k: usize| if k == 0 { self.last } else { frames[k - 1] };
        while self.phase <= frames.len() as f64 {
            let k = self.phase.floor() as usize;
            let t = (self.phase - k as f64) as f32;
            let a = at(k);
            let b = if k < frames.len() { frames[k] } else { a };
            out.push(a[0] + (b[0] - a[0]) * t);
            out.push(a[1] + (b[1] - a[1]) * t);
            self.phase += step;
        }
        self.phase -= frames.len() as f64;
        self.last = frames[frames.len() - 1];
    }
}

/// Interleaved stereo frames waiting for the device, at most `limit` samples of them.
#[derive(Debug)]
pub struct Queue {
    samples: VecDeque<f32>,
    limit: usize,
    /// Samples dropped so far to stay within the limit.
    dropped: u64,
    /// The samples to hold before playing (see [`LEAD`]).
    lead: usize,
    /// Playing, as opposed to waiting for the lead; and whether it ever played.
    playing: bool,
    started: bool,
    /// Samples of silence played since it first started because it had too little: the gaps heard.
    starved: u64,
    /// Samples played as silence while the queue held something short of its lead.
    waited: usize,
}

impl Queue {
    pub fn new(limit: usize) -> Queue {
        Queue {
            samples: VecDeque::new(),
            limit: limit & !1,
            dropped: 0,
            lead: 0,
            playing: false,
            started: false,
            starved: 0,
            waited: 0,
        }
    }

    /// The queue waits to hold `lead` samples before playing, at the start and after running dry.
    pub fn with_lead(mut self, lead: usize) -> Queue {
        self.lead = lead & !1;
        self
    }

    /// Adds `samples`, dropping the oldest frames past the limit. The limit bounds what was queued before: a batch
    /// longer than the limit is kept whole.
    pub fn push(&mut self, samples: &[f32]) {
        self.samples.extend(samples);
        let limit = self.limit.max(samples.len());
        // Whole frames only, so left and right keep their places.
        let excess = (self.samples.len().saturating_sub(limit) + 1) & !1;
        let excess = excess.min(self.samples.len());
        self.samples.drain(..excess);
        self.dropped += excess as u64;
    }

    /// Fills `out` from the front of the queue, and with silence once it runs out or while it waits for its lead.
    pub fn fill(&mut self, out: &mut [f32]) {
        for o in out {
            // A queue starts once it holds its lead, or once what it holds has waited as long as the lead would
            // take to play (the last samples of a stream, which no more follow).
            if !self.playing && !self.samples.is_empty() {
                if self.samples.len() >= self.lead.max(1) || self.waited >= self.lead {
                    self.playing = true;
                    self.started = true;
                    self.waited = 0;
                } else {
                    self.waited += 1;
                }
            }
            let next = if self.playing {
                self.samples.pop_front()
            } else {
                None
            };
            match next {
                Some(v) => *o = v,
                None => {
                    *o = 0.0;
                    self.playing = false;
                    if self.started {
                        self.starved += 1;
                    }
                }
            }
        }
        // Drained to the last sample: the next samples wait for the lead too.
        if self.samples.is_empty() {
            self.playing = false;
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.samples.len()
    }
}

/// One port's converter and queue.
#[derive(Debug)]
struct Port {
    port: u32,
    opening: u64,
    converter: Converter,
    queue: Queue,
}

/// The ports' queues, mixed into one output: ports play at the same time, not one after another.
#[derive(Debug)]
pub struct Mixer {
    rate: u32,
    limit: usize,
    lead: usize,
    ports: Vec<Port>,
    scratch: Vec<f32>,
    mixed: Vec<f32>,
}

impl Mixer {
    pub fn new(rate: u32, limit: usize) -> Mixer {
        Mixer {
            rate,
            limit,
            lead: 0,
            ports: Vec::new(),
            scratch: Vec::new(),
            mixed: Vec::new(),
        }
    }

    /// Each port's queue waits to hold `lead` samples before playing (see [`Queue::with_lead`]).
    pub fn with_lead(mut self, lead: usize) -> Mixer {
        self.lead = lead;
        self
    }

    /// Seconds of silence played, over every port, because a queue ran dry after it had started.
    pub fn starved_s(&self) -> f64 {
        let samples: u64 = self.ports.iter().map(|p| p.queue.starved).sum();
        samples as f64 / 2.0 / f64::from(self.rate)
    }

    /// Queues each block on its own port's queue, in order.
    pub fn push(&mut self, blocks: &[AudioBlock]) {
        for b in blocks {
            let i = match self.ports.iter().position(|p| p.port == b.port) {
                Some(i) => i,
                None => {
                    self.ports.push(Port {
                        port: b.port,
                        opening: b.opening,
                        converter: Converter::new(self.rate),
                        queue: Queue::new(self.limit).with_lead(self.lead),
                    });
                    self.ports.len() - 1
                }
            };
            let port = &mut self.ports[i];
            if port.opening != b.opening {
                // The handle was released and opened again: a new stream, which owes nothing to the old one's
                // last frames. What the old one queued still plays first.
                port.opening = b.opening;
                port.converter = Converter::new(self.rate);
            }
            self.scratch.clear();
            port.converter.convert(b, &mut self.scratch);
            port.queue.push(&self.scratch);
        }
    }

    /// Seconds of audio dropped so far, over every port, because it arrived faster than it played.
    pub fn dropped_s(&self) -> f64 {
        let samples: u64 = self.ports.iter().map(|p| p.queue.dropped).sum();
        samples as f64 / 2.0 / f64::from(self.rate)
    }

    /// Fills `out` with the sum of every port's next frames, held within full scale; silence where none has any.
    pub fn fill(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        self.mixed.resize(out.len(), 0.0);
        for port in &mut self.ports {
            port.queue.fill(&mut self.mixed);
            for (o, m) in out.iter_mut().zip(&self.mixed) {
                *o += m;
            }
        }
        for o in out {
            *o = o.clamp(-1.0, 1.0);
        }
    }
}

/// What the samples are multiplied by at a volume of `0..=FULL_VOLUME`. Squared, because loudness is heard on a
/// curve: half the steps sound about half as loud.
fn gain(volume: u32) -> f32 {
    let part = volume.min(FULL_VOLUME) as f32 / FULL_VOLUME as f32;
    part * part
}

/// Whether a stream error means the device plays no more: it is gone, or the stream must be rebuilt. Other errors
/// are notices the stream survives (a reroute to a new default device, a glitch, no real-time priority).
fn stops_the_stream(kind: cpal::ErrorKind) -> bool {
    matches!(
        kind,
        cpal::ErrorKind::DeviceNotAvailable
            | cpal::ErrorKind::StreamInvalidated
            | cpal::ErrorKind::HostUnavailable
    )
}

/// The host's output device, playing what [`Speaker::play`] is given.
pub struct Speaker {
    mixer: Arc<Mutex<Mixer>>,
    /// Set when the stream reports an error that stops it: the device no longer plays what is queued.
    failed: Arc<AtomicBool>,
    // Kept alive: dropping it stops the sound.
    _stream: cpal::Stream,
}

impl Speaker {
    /// Opens the output device called `wanted`, or the default one when none is wanted or the one wanted is gone,
    /// or says why it could not. `volume` is read as the sound plays.
    pub fn open(volume: Arc<AtomicU32>, wanted: Option<&str>) -> Result<Speaker, String> {
        let (device, found) = audiodev::open(wanted).ok_or("no output device")?;
        if !found {
            eprintln!(
                "-- the sound output {:?} is not there: using the default",
                wanted.unwrap_or_default()
            );
        }
        let supported = device.default_output_config().map_err(|e| e.to_string())?;
        if supported.sample_format() != cpal::SampleFormat::F32 {
            return Err(format!(
                "the device takes {:?} samples, not 32-bit floats",
                supported.sample_format()
            ));
        }
        let config: cpal::StreamConfig = supported.config();
        let rate = config.sample_rate;
        let channels = usize::from(config.channels);
        if channels == 0 {
            return Err("the device has no channels".into());
        }
        let mixer = Arc::new(Mutex::new(
            Mixer::new(rate, (MAX_QUEUED * rate as f32) as usize * 2)
                .with_lead((LEAD * rate as f32) as usize * 2),
        ));
        let from = mixer.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let mut stereo = Vec::new();
        let stream = device
            .build_output_stream::<f32, _, _>(
                config,
                move |out: &mut [f32], _| {
                    let frames = out.len() / channels;
                    stereo.resize(frames * 2, 0.0);
                    match from.lock() {
                        Ok(mut m) => m.fill(&mut stereo),
                        Err(_) => stereo.fill(0.0),
                    }
                    let gain = gain(volume.load(Ordering::Relaxed));
                    stereo.iter_mut().for_each(|s| *s *= gain);
                    // Left and right to the first two channels; a mono device gets their mean, others silence.
                    for (o, s) in out.chunks_exact_mut(channels).zip(stereo.chunks_exact(2)) {
                        match o.len() {
                            1 => o[0] = (s[0] + s[1]) / 2.0,
                            _ => {
                                o.fill(0.0);
                                o[0] = s[0];
                                o[1] = s[1];
                            }
                        }
                    }
                },
                {
                    let failed = failed.clone();
                    move |e: cpal::Error| {
                        eprintln!("-- audio: {e}");
                        if stops_the_stream(e.kind()) {
                            failed.store(true, Ordering::Relaxed);
                        }
                    }
                },
                None,
            )
            .map_err(|e| e.to_string())?;
        stream.play().map_err(|e| e.to_string())?;
        Ok(Speaker {
            mixer,
            failed,
            _stream: stream,
        })
    }

    /// Queues the game's blocks for the device.
    pub fn play(&mut self, blocks: &[AudioBlock]) {
        if let Ok(mut m) = self.mixer.lock() {
            m.push(blocks);
        }
    }

    /// Whether the stream has reported an error since it opened; the caller then plays nothing more on it.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Seconds of gaps heard so far (see [`Mixer::starved_s`]).
    pub fn starved_s(&self) -> f64 {
        self.mixer.lock().map(|m| m.starved_s()).unwrap_or(0.0)
    }

    /// Seconds of audio dropped so far (see [`Mixer::dropped_s`]).
    pub fn dropped_s(&self) -> f64 {
        self.mixer.lock().map(|m| m.dropped_s()).unwrap_or(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(freq: u32, channels: u16, samples: &[i16]) -> AudioBlock {
        on(0, freq, channels, samples)
    }

    fn on(port: u32, freq: u32, channels: u16, samples: &[i16]) -> AudioBlock {
        opened(port, 0, freq, channels, samples)
    }

    fn opened(port: u32, opening: u64, freq: u32, channels: u16, samples: &[i16]) -> AudioBlock {
        AudioBlock {
            port,
            opening,
            freq,
            channels,
            samples: samples.to_vec(),
        }
    }

    #[test]
    fn the_volume_goes_from_silence_to_the_sound_as_it_is() {
        assert_eq!(gain(0), 0.0);
        assert_eq!(gain(FULL_VOLUME / 2), 0.25);
        assert_eq!(gain(FULL_VOLUME), 1.0);
        assert_eq!(gain(FULL_VOLUME + 1), 1.0);
    }

    #[test]
    fn a_block_at_the_device_rate_is_played_as_it_is() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        c.convert(&block(48000, 2, &[16384, -16384, 0, 32767]), &mut out);
        assert_eq!(out, vec![0.5, -0.5, 0.0, 32767.0 / 32768.0]);
    }

    #[test]
    fn a_mono_block_plays_on_both_sides() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        c.convert(&block(48000, 1, &[8192, -8192]), &mut out);
        assert_eq!(out, vec![0.25, 0.25, -0.25, -0.25]);
    }

    #[test]
    fn a_lower_rate_is_interpolated_and_blocks_join_smoothly() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        c.convert(&block(24000, 1, &[0, 16384]), &mut out);
        c.convert(&block(24000, 1, &[0]), &mut out);
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        // Every input frame, with the midpoint between each two, across the join of the blocks.
        assert_eq!(left, vec![0.0, 0.25, 0.5, 0.25, 0.0]);
    }

    #[test]
    fn many_blocks_keep_the_rate_ratio() {
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        for _ in 0..100 {
            c.convert(&block(44100, 2, &[0; 2 * 441]), &mut out);
        }
        // 1 s of 44.1 kHz is 48 000 frames, give or take the one in flight.
        assert!(
            (47_999..=48_001).contains(&(out.len() / 2)),
            "{}",
            out.len()
        );
    }

    #[test]
    fn a_fresh_batch_longer_than_the_limit_is_kept_whole() {
        // A guest buffer may be longer than the queue's bound (16 384 frames at 48 kHz is 0.34 s): what bounds the
        // queue is the backlog before it, not the batch itself.
        let mut q = Queue::new(4);
        q.push(&[1.0, 2.0]);
        q.push(&[3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
        assert_eq!(q.len(), 6);
        let mut out = [0.0; 6];
        q.fill(&mut out);
        assert_eq!(out, [3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    }

    #[test]
    fn a_queue_with_a_lead_starts_playing_once_it_holds_the_lead() {
        let mut q = Queue::new(16).with_lead(4);
        q.push(&[1.0, 2.0]);
        let mut out = [9.0; 2];
        q.fill(&mut out);
        assert_eq!(out, [0.0, 0.0]);
        assert_eq!(q.len(), 2, "nothing is taken before the lead");
        assert_eq!(q.starved, 0, "waiting to start is not a gap");
        q.push(&[3.0, 4.0]);
        q.fill(&mut out);
        assert_eq!(out, [1.0, 2.0]);
    }

    #[test]
    fn a_queue_that_runs_dry_counts_the_gap_and_waits_for_its_lead_again() {
        let mut q = Queue::new(16).with_lead(4);
        q.push(&[1.0, 2.0, 3.0, 4.0]);
        let mut out = [9.0; 6];
        q.fill(&mut out);
        assert_eq!(out, [1.0, 2.0, 3.0, 4.0, 0.0, 0.0]);
        assert_eq!(q.starved, 2);
        let mut two = [9.0; 2];
        q.push(&[5.0, 6.0]);
        q.fill(&mut two);
        assert_eq!(two, [0.0, 0.0], "a little is not enough to start again");
        assert_eq!(q.starved, 4);
        q.push(&[7.0, 8.0]);
        q.fill(&mut two);
        assert_eq!(two, [5.0, 6.0]);
    }

    #[test]
    fn a_tail_shorter_than_the_lead_plays_once_it_has_waited_as_long_as_the_lead() {
        let mut q = Queue::new(16).with_lead(4);
        q.push(&[1.0, 2.0]);
        let mut wait = [9.0; 4];
        q.fill(&mut wait);
        assert_eq!(wait, [0.0; 4]);
        let mut tail = [9.0; 3];
        q.fill(&mut tail);
        assert_eq!(tail, [1.0, 2.0, 0.0]);
    }

    #[test]
    fn a_queue_drained_to_the_last_sample_waits_for_its_lead_again() {
        let mut q = Queue::new(16).with_lead(4);
        q.push(&[1.0, 2.0, 3.0, 4.0]);
        let mut four = [9.0; 4];
        q.fill(&mut four);
        assert_eq!(four, [1.0, 2.0, 3.0, 4.0]);
        q.push(&[5.0, 6.0]);
        let mut two = [9.0; 2];
        q.fill(&mut two);
        assert_eq!(two, [0.0, 0.0]);
    }

    #[test]
    fn the_queue_drops_the_oldest_frames_and_plays_silence_once_empty() {
        let mut q = Queue::new(4);
        q.push(&[1.0, 2.0, 3.0, 4.0]);
        q.push(&[5.0, 6.0]);
        assert_eq!(q.len(), 4);
        assert_eq!(q.dropped, 2);
        let mut out = [9.0; 6];
        q.fill(&mut out);
        assert_eq!(out, [3.0, 4.0, 5.0, 6.0, 0.0, 0.0]);
    }

    #[test]
    fn two_ports_play_at_the_same_time_mixed() {
        let mut m = Mixer::new(48000, 64);
        // 0.1 s on each of two ports, as two threads would output them together.
        m.push(&[
            on(0, 48000, 1, &[8192, 8192]),
            on(1, 48000, 1, &[16384, -16384]),
        ]);
        let mut out = [9.0; 6];
        m.fill(&mut out);
        assert_eq!(out, [0.75, 0.75, -0.25, -0.25, 0.0, 0.0]);
    }

    #[test]
    fn the_mix_is_held_within_full_scale_and_one_port_keeps_its_order() {
        let mut m = Mixer::new(48000, 64);
        m.push(&[on(0, 48000, 1, &[32767]), on(1, 48000, 1, &[32767])]);
        m.push(&[on(0, 48000, 1, &[-8192])]);
        let mut out = [0.0; 4];
        m.fill(&mut out);
        assert_eq!(out, [1.0, 1.0, -0.25, -0.25]);
    }

    #[test]
    fn a_new_input_rate_starts_the_conversion_afresh() {
        // A released handle may be opened again at another rate: the new frames play as they are, not from the
        // half-frame position the old rate left.
        let mut c = Converter::new(48000);
        let mut out = Vec::new();
        c.convert(&block(24000, 1, &[16384, 16384]), &mut out);
        out.clear();
        c.convert(&block(48000, 1, &[-16384, 16384]), &mut out);
        assert_eq!(out, vec![-0.5, -0.5, 0.5, 0.5]);
    }

    #[test]
    fn only_a_lost_device_or_stream_stops_the_sound() {
        use cpal::ErrorKind::*;
        for kind in [DeviceNotAvailable, StreamInvalidated, HostUnavailable] {
            assert!(stops_the_stream(kind), "{kind:?}");
        }
        // Notices the stream survives: rerouted to a new default device, a glitch, no real-time priority, busy.
        for kind in [DeviceChanged, Xrun, RealtimeDenied, DeviceBusy] {
            assert!(!stops_the_stream(kind), "{kind:?}");
        }
    }

    #[test]
    fn a_port_opened_again_at_the_same_rate_starts_afresh() {
        // The same handle, released and opened again at the same rate: the new opening's first frame is not
        // blended with the last frame of the old one.
        let mut m = Mixer::new(48000, 64);
        m.push(&[opened(0, 1, 24000, 1, &[16384, 16384])]);
        let mut out = [0.0; 6];
        m.fill(&mut out);
        m.push(&[opened(0, 2, 24000, 1, &[-16384, 16384])]);
        m.fill(&mut out);
        assert_eq!(out, [-0.5, -0.5, 0.0, 0.0, 0.5, 0.5]);
    }
}
