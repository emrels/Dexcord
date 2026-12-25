//! The menu's opening chime, synthesized rather than shipped as a file.
//!
//! One warm chord that bends up into place, swells as the light reaches the
//! window edges and dies away in its own reverb.

use std::f32::consts::{FRAC_PI_2, TAU};

/// Samples per second.
pub const RATE: u32 = 44_100;
const SECONDS: f32 = 1.8;
/// The last part, faded so that the chime ends in true silence.
const FADE: f32 = 0.6;
const PEAK: f32 = 0.3;

/// A note of the chord.
struct Voice {
    /// Pitch in hertz.
    pitch: f32,
    level: f32,
    /// Seconds before it enters, how long it swells and how fast it dies.
    delay: f32,
    swell: f32,
    decay: f32,
}

const fn voice(pitch: f32, level: f32, delay: f32, swell: f32, decay: f32) -> Voice {
    Voice {
        pitch,
        level,
        delay,
        swell,
        decay,
    }
}

/// Higher notes enter a moment later, so the sound opens up like the light.
const CHORD: [Voice; 7] = [
    voice(146.83, 0.50, 0.0, 0.245, 0.45),
    voice(220.00, 0.42, 0.0, 0.245, 0.45),
    voice(369.99, 0.36, 0.021, 0.266, 0.425),
    voice(554.37, 0.24, 0.056, 0.28, 0.375),
    voice(659.25, 0.20, 0.084, 0.294, 0.35),
    voice(880.00, 0.11, 0.126, 0.315, 0.30),
    voice(1479.98, 0.05, 0.154, 0.315, 0.25),
];

/// The chime as a stereo, 16-bit PCM WAV file.
pub fn wav() -> Vec<u8> {
    let samples = (SECONDS * RATE as f32) as usize;
    let dry = chord(samples);
    let wet = [reverb(&dry[0], 0), reverb(&dry[1], 23)];

    let mut frames: Vec<[f32; 2]> = (0..samples)
        .map(|i| [0, 1].map(|side| 0.75 * dry[side][i] + 0.6 * wet[side][i]))
        .collect();
    let loudest = frames
        .iter()
        .flatten()
        .fold(0.0f32, |max, s| max.max(s.abs()));
    for (index, frame) in frames.iter_mut().enumerate() {
        let left = (samples - 1 - index) as f32 / (FADE * RATE as f32);
        let tail = (FRAC_PI_2 * left.min(1.0)).sin().powi(2);
        let gain = PEAK / loudest * tail;
        *frame = frame.map(|s| s * gain);
    }
    encode(&frames)
}

/// The dry chord, one buffer for each speaker.
fn chord(samples: usize) -> [Vec<f32>; 2] {
    let mut out = [vec![0.0f32; samples], vec![0.0f32; samples]];
    for (index, voice) in CHORD.iter().enumerate() {
        // Two copies a fraction of a hertz apart, one mostly on each side,
        // make the note wide and alive.
        let apart = 0.6 + 0.1 * index as f32;
        let mut phases = [0.0f32; 2];
        for i in 0..samples {
            let t = i as f32 / RATE as f32;
            let bend = 1.0 - 0.045 * (-t / 0.10).exp();
            let [first, second] = [(0, -apart), (1, apart)].map(|(side, shift)| {
                let step = TAU * (voice.pitch * bend + shift) / RATE as f32;
                phases[side] = (phases[side] + step) % TAU;
                phases[side].sin() + 0.12 * (2.0 * phases[side]).sin()
            });
            let level = voice.level * envelope(voice, index, t);
            out[0][i] += level * (0.85 * first + 0.15 * second);
            out[1][i] += level * (0.15 * first + 0.85 * second);
        }
    }
    out
}

fn envelope(voice: &Voice, index: usize, t: f32) -> f32 {
    let since = t - voice.delay;
    if since < 0.0 {
        return 0.0;
    }
    let shape = if since < voice.swell {
        (FRAC_PI_2 * since / voice.swell).sin().powi(2)
    } else {
        (-(since - voice.swell) / voice.decay).exp()
    };
    // The high notes sparkle.
    if voice.pitch > 600.0 {
        shape * (1.0 + 0.22 * (TAU * 5.5 * t + index as f32 * 1.7).sin())
    } else {
        shape
    }
}

/// Four damped echoes side by side, then two that smear them into a tail.
fn reverb(input: &[f32], spread: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; input.len()];
    for length in [1557, 1617, 1491, 1422] {
        let mut line = vec![0.0f32; length + spread];
        let mut low = 0.0f32;
        for (i, (sample, sum)) in input.iter().zip(&mut out).enumerate() {
            let at = i % line.len();
            let echo = line[at];
            low = echo * 0.7 + low * 0.3;
            line[at] = sample + low * 0.74;
            *sum += echo / 4.0;
        }
    }
    for length in [225, 556] {
        let mut line = vec![0.0f32; length + spread];
        for (i, sample) in out.iter_mut().enumerate() {
            let at = i % line.len();
            let echo = line[at];
            line[at] = *sample + echo * 0.5;
            *sample = echo - *sample;
        }
    }
    out
}

fn encode(frames: &[[f32; 2]]) -> Vec<u8> {
    let data = frames.len() * 4;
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
    for sample in frames.iter().flatten() {
        let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
        wav.extend(value.to_le_bytes());
    }
    wav
}
