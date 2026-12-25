//! The menu's opening chime, synthesized rather than shipped as a file.
//!
//! An E flat chord with an added ninth: a faint swell, a warm strike as the
//! light bursts out of the button, and a soft tail.

use std::f32::consts::FRAC_PI_2;
use std::f64::consts::TAU;

/// Samples per second.
pub const RATE: u32 = 44_100;
const SECONDS: f32 = 1.2;
/// The last part, faded so that the chime ends in true silence.
const FADE: f32 = 0.35;
const PEAK: f32 = 0.44;
/// Seconds of quiet swelling before the chord is struck, and of the strike.
const STRIKE: f32 = 0.09;
const RISE: f32 = 0.085;

/// A note of the chord.
struct Voice {
    /// Pitch in hertz.
    pitch: f64,
    level: f32,
    /// Seconds it lags behind the strike.
    late: f32,
    /// Where each of the detuned copies starts in its cycle, by speaker.
    phases: [[f32; 3]; 2],
}

const fn voice(pitch: f64, level: f32, late: f32, phases: [[f32; 3]; 2]) -> Voice {
    Voice {
        pitch,
        level,
        late,
        phases,
    }
}

#[rustfmt::skip]
const CHORD: [Voice; 10] = [
    voice(116.54, 0.55, 0.0, [[3.9276, 5.6374, 4.8738], [1.4150, 1.8860, 5.4887]]),
    voice(155.56, 0.75, 0.0, [[0.0331, 5.1599, 5.0081], [2.9401, 1.9040, 1.7494]]),
    voice(196.00, 0.55, 0.0, [[1.6014, 2.7965, 3.1702], [3.4777, 6.2549, 4.9804]]),
    voice(233.08, 0.55, 0.004, [[3.9093, 6.2138, 1.3528], [1.0066, 3.8487, 0.2761]]),
    voice(349.23, 0.70, 0.006, [[0.2242, 3.2351, 2.9293], [5.7627, 3.9535, 3.2303]]),
    voice(392.00, 0.45, 0.01, [[3.1219, 1.5552, 0.0741], [1.2089, 4.3482, 1.2604]]),
    voice(466.16, 0.95, 0.0, [[2.3219, 0.0235, 5.2153], [0.9705, 1.6814, 5.5313]]),
    voice(932.33, 0.16, 0.012, [[3.2031, 5.3228, 4.0195], [4.6607, 0.5749, 3.4001]]),
    voice(1567.98, 0.05, 0.02, [[3.1904, 5.4748, 2.2699], [3.7585, 0.3723, 2.4356]]),
    voice(1864.66, 0.05, 0.028, [[2.0297, 0.9437, 5.1292], [2.3841, 6.1497, 3.7070]]),
];

/// The chime as a stereo, 16-bit PCM WAV file.
pub fn wav() -> Vec<u8> {
    let samples = (f64::from(SECONDS) * f64::from(RATE)).round() as usize;
    let dry = chord(samples);
    let wet = [reverb(&dry[0], 0), reverb(&dry[1], 37)];

    let mut frames: Vec<[f32; 2]> = (0..samples)
        .map(|i| {
            let left = (samples - 1 - i) as f32 / (FADE * RATE as f32);
            let tail = (FRAC_PI_2 * left.min(1.0)).sin().powi(2);
            let [l, r] = [0, 1].map(|side| (0.8 * dry[side][i] + 0.5 * wet[side][i]) * tail);
            // A little of each side in the other, so it holds together.
            [0.88 * l + 0.12 * r, 0.88 * r + 0.12 * l]
        })
        .collect();
    let loudest = frames
        .iter()
        .flatten()
        .fold(0.0f32, |max, s| max.max(s.abs()));
    for frame in &mut frames {
        *frame = frame.map(|s| s * PEAK / loudest);
    }
    encode(&frames)
}

/// The dry chord, one buffer for each speaker.
fn chord(samples: usize) -> [Vec<f32>; 2] {
    let mut out = [vec![0.0f32; samples], vec![0.0f32; samples]];
    for voice in &CHORD {
        for i in 0..samples {
            let t = i as f64 / f64::from(RATE);
            let level = voice.level * envelope(voice.late, t as f32);
            for (side, buffer) in out.iter_mut().enumerate() {
                // Three slightly detuned copies per speaker: wide and soft.
                let lean = if side == 0 { -1.0 } else { 1.0 };
                let mut sum = 0.0;
                for (shift, phase) in [-1.3, 0.15, 1.6].into_iter().zip(voice.phases[side]) {
                    let pitch = voice.pitch + shift * lean * (0.6 + voice.pitch / 900.0);
                    let angle = TAU * pitch * t + f64::from(phase);
                    sum += (angle.sin() + 0.07 * (2.0 * angle).sin()) / 3.0;
                }
                buffer[i] += level * sum as f32;
            }
        }
    }
    out
}

/// A quick strike that falls fast and then lingers, after a faint swell.
fn envelope(late: f32, t: f32) -> f32 {
    let swell = |x: f32| (FRAC_PI_2 * x.clamp(0.0, 1.0)).sin().powi(2);
    let since = t - STRIKE - late;
    let after = (since - RISE).max(0.0);
    let fall = 0.78 * (-after / 0.11).exp() + 0.22 * (-after / 0.5).exp();
    let before = 0.05 * swell(t / STRIKE) * (-since.max(0.0) / 0.08).exp();
    swell(since / RISE) * fall + before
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
            line[at] = sample + low * 0.65;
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
