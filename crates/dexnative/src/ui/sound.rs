//! The menu's own sounds, synthesized rather than shipped as files.
//!
//! Opening is timed to the wave: air rushing away from the button, then four
//! glassy notes as it strikes the window, moving from right to left with it.

use std::f32::consts::TAU;

/// Samples per second of every sound.
pub const RATE: u32 = 44_100;

/// Which sound to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cue {
    Open,
    Close,
}

/// The cue as a stereo, 16-bit PCM WAV file.
pub fn wav(cue: Cue) -> Vec<u8> {
    let mix = match cue {
        Cue::Open => opening(),
        Cue::Close => closing(),
    };
    encode(&mix)
}

/// Stereo samples being built up.
struct Mix {
    frames: Vec<[f32; 2]>,
}

impl Mix {
    fn new(seconds: f32) -> Self {
        Self {
            frames: vec![[0.0; 2]; (seconds * RATE as f32) as usize],
        }
    }

    /// Add `sample(t)` from `start` seconds on, placed at `pan(t)`, where `-1`
    /// is the left speaker and `1` the right one.
    fn add(&mut self, start: f32, mut sample: impl FnMut(f32) -> f32, pan: impl Fn(f32) -> f32) {
        let first = (start * RATE as f32) as usize;
        for (index, frame) in self.frames.iter_mut().enumerate().skip(first) {
            let t = (index - first) as f32 / RATE as f32;
            let value = sample(t);
            // Equal power, so the loudness stays put while it moves.
            let angle = (pan(t).clamp(-1.0, 1.0) + 1.0) * TAU / 8.0;
            frame[0] += value * angle.cos();
            frame[1] += value * angle.sin();
        }
    }

    /// A few decaying echoes, crossing sides, for a sense of space.
    fn echo(&mut self, amount: f32) {
        for (delay, side) in [(0.067, 0), (0.109, 1)] {
            let lag = (delay * RATE as f32) as usize;
            for index in lag..self.frames.len() {
                let from = self.frames[index - lag];
                self.frames[index][side] += from[1 - side] * amount;
            }
        }
    }

    /// Scale to `peak` and end in silence.
    fn finish(mut self, peak: f32) -> Self {
        let loudest = self
            .frames
            .iter()
            .flatten()
            .fold(0.0f32, |max, s| max.max(s.abs()));
        let gain = if loudest > 0.0 { peak / loudest } else { 0.0 };
        let fade = (RATE as usize / 10).min(self.frames.len());
        let end = self.frames.len();
        for (index, frame) in self.frames.iter_mut().enumerate() {
            let tail = ((end - 1 - index) as f32 / fade as f32).min(1.0);
            frame[0] *= gain * tail;
            frame[1] *= gain * tail;
        }
        self
    }
}

/// A note with a soft attack that rings and dies away, two voices slightly
/// apart so that it shimmers.
fn bell(frequency: f32, ring: f32) -> impl FnMut(f32) -> f32 {
    move |t| {
        let attack = (t / 0.012).min(1.0);
        let tone = (TAU * frequency * t).sin() + 0.7 * (TAU * frequency * 1.004 * t).sin();
        let glint = 0.25 * (TAU * frequency * 2.01 * t).sin() * (-t / (ring * 0.3)).exp();
        attack * (tone + glint) * (-t / ring).exp()
    }
}

/// Noise through a band that glides from `from` to `to` hertz over `length`
/// seconds, swelling and fading with it.
fn air(from: f32, to: f32, length: f32) -> impl FnMut(f32) -> f32 {
    let mut seed = 0x2545_f491u32;
    let (mut low, mut band) = (0.0f32, 0.0f32);
    move |t| {
        if t >= length {
            return 0.0;
        }
        // A small, repeatable random generator.
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        let noise = (seed as f32 / u32::MAX as f32) * 2.0 - 1.0;

        let place = t / length;
        let centre = from * (to / from).powf(place);
        let f = 2.0 * (TAU / 2.0 * centre / RATE as f32).sin();
        low += f * band;
        let high = noise - low - 0.4 * band;
        band += f * high;
        band * (TAU / 2.0 * place).sin().powi(2)
    }
}

fn opening() -> Mix {
    let mut mix = Mix::new(1.3);
    // The press: a low bloom under the button, on the right.
    let mut phase = 0.0f32;
    mix.add(
        0.0,
        move |t| {
            phase += TAU * (70.0 + 90.0 * (-t / 0.05).exp()) / RATE as f32;
            0.4 * phase.sin() * (t / 0.006).min(1.0) * (-t / 0.085).exp()
        },
        |_| 0.5,
    );
    // The wave leaving, sweeping up and across.
    let mut rush = air(350.0, 2800.0, 0.72);
    mix.add(0.0, move |t| 0.11 * rush(t), |t| 0.75 - t * 1.9);
    // It strikes the edges: E, B, G sharp and F sharp above.
    let notes = [
        (0.09, 659.25, 0.34, 0.6),
        (0.19, 987.77, 0.30, 0.25),
        (0.31, 1318.5, 0.28, -0.25),
        (0.45, 1479.98, 0.36, -0.6),
    ];
    for (start, frequency, ring, pan) in notes {
        let mut note = bell(frequency, ring);
        mix.add(start, move |t| 0.16 * note(t), move |_| pan);
    }
    mix.echo(0.28);
    mix.finish(0.32)
}

fn closing() -> Mix {
    let mut mix = Mix::new(0.4);
    let mut rush = air(2600.0, 400.0, 0.24);
    mix.add(0.0, move |t| 0.2 * rush(t), |t| -0.3 + t * 3.0);
    for (start, frequency, pan) in [(0.0, 987.77, 0.1), (0.06, 659.25, 0.4)] {
        let mut note = bell(frequency, 0.09);
        mix.add(start, move |t| 0.16 * note(t), move |_| pan);
    }
    mix.echo(0.2);
    mix.finish(0.2)
}

fn encode(mix: &Mix) -> Vec<u8> {
    let data = mix.frames.len() * 4;
    let mut wav = Vec::with_capacity(44 + data);
    wav.extend(b"RIFF");
    wav.extend((36 + data as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    // PCM, two channels.
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 4).to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((data as u32).to_le_bytes());
    for sample in mix.frames.iter().flatten() {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        wav.extend(value.to_le_bytes());
    }
    wav
}
