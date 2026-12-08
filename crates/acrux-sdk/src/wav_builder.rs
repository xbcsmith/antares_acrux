// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Pure-Rust PCM16 mono `.wav` generator for test campaign audio fixtures.
//!
//! Every clip is synthesized from tones and seeded noise, so repeated runs on the
//! same platform write byte-identical files. Looping clips fade or cross-fade
//! their ends so they repeat without a click.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

/// Sample rate in hertz of every generated test clip.
pub const TEST_AUDIO_SAMPLE_RATE: u32 = 11_025;

/// Size in bytes of the canonical RIFF/WAVE header written before the samples.
pub const WAV_HEADER_LEN: usize = 44;

/// Largest sample count whose RIFF chunk sizes still fit in a `u32`.
const MAX_SAMPLES: usize = ((u32::MAX - 36) / 2) as usize;

/// How one fixture clip is synthesized.
#[derive(Debug, Clone, Copy)]
enum Synth {
    /// Looping note sequence in hertz, each note lasting `note_secs`.
    Melody {
        notes: &'static [f32],
        note_secs: f32,
    },
    /// Looping low-passed noise; `smoothing` in `(0, 1]`, smaller is darker.
    Wind { secs: f32, smoothing: f32 },
    /// Looping sparse pitched drops at the given start times.
    Drips { secs: f32, starts: &'static [f32] },
    /// One-shot tone gliding from `from_hz` to `to_hz`.
    Sweep { from_hz: f32, to_hz: f32, secs: f32 },
    /// One-shot decaying noise burst.
    Thud { secs: f32, smoothing: f32 },
}

const fn sweep(from_hz: f32, to_hz: f32, secs: f32) -> Synth {
    Synth::Sweep {
        from_hz,
        to_hz,
        secs,
    }
}

/// Fixture clips as `(file stem, recipe, peak amplitude)`.
const TEST_CLIPS: [(&str, Synth, f32); 14] = [
    (
        "meadow_theme",
        Synth::Melody {
            notes: &[392.0, 440.0, 523.25, 587.33, 523.25, 440.0],
            note_secs: 0.5,
        },
        0.35,
    ),
    (
        "crypt_theme",
        Synth::Melody {
            notes: &[110.0, 130.81, 103.83, 98.0],
            note_secs: 0.8,
        },
        0.40,
    ),
    (
        "meadow_wind",
        Synth::Wind {
            secs: 3.0,
            smoothing: 0.08,
        },
        0.25,
    ),
    (
        "crypt_drips",
        Synth::Drips {
            secs: 3.0,
            starts: &[0.2, 1.15, 1.45, 2.4],
        },
        0.35,
    ),
    ("ui_click", sweep(1400.0, 900.0, 0.04), 0.50),
    ("lead_switch", sweep(520.0, 880.0, 0.12), 0.45),
    ("move_order", sweep(700.0, 620.0, 0.08), 0.40),
    ("blocked", sweep(180.0, 120.0, 0.18), 0.55),
    (
        "footstep",
        Synth::Thud {
            secs: 0.09,
            smoothing: 0.15,
        },
        0.45,
    ),
    ("interact_npc", sweep(330.0, 440.0, 0.25), 0.45),
    ("interact_monster", sweep(140.0, 70.0, 0.40), 0.60),
    (
        "interact_door",
        Synth::Thud {
            secs: 0.35,
            smoothing: 0.05,
        },
        0.60,
    ),
    ("interact_container", sweep(260.0, 390.0, 0.18), 0.45),
    ("interact_item", sweep(780.0, 1560.0, 0.15), 0.40),
];

/// Encodes mono 16-bit PCM `samples` as a complete RIFF/WAVE file.
///
/// Samples beyond the RIFF 4 GiB size limit are dropped.
///
/// # Examples
///
/// ```
/// use acrux_sdk::wav_builder::{WAV_HEADER_LEN, encode_wav_pcm16_mono};
///
/// let wav = encode_wav_pcm16_mono(8_000, &[0, 1000, -1000]);
/// assert_eq!(&wav[0..4], b"RIFF");
/// assert_eq!(&wav[8..12], b"WAVE");
/// assert_eq!(wav.len(), WAV_HEADER_LEN + 6);
/// ```
#[must_use]
pub fn encode_wav_pcm16_mono(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    let samples = &samples[..samples.len().min(MAX_SAMPLES)];
    // Cannot truncate: the length is capped at MAX_SAMPLES above.
    let data_len = (samples.len() * 2) as u32;

    let mut out = Vec::with_capacity(WAV_HEADER_LEN + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // channels
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&sample_rate.saturating_mul(2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Writes every test campaign clip into `<campaign_dir>/assets/audio/`.
///
/// Returns the written paths in deterministic order. File stems match the
/// logical IDs declared in the test campaign's `data/audio.ron`.
///
/// # Errors
///
/// Returns [`std::io::Error`] if directory creation or writing any file fails.
///
/// # Examples
///
/// ```
/// use acrux_sdk::wav_builder::write_test_campaign_audio;
///
/// let dir = std::env::temp_dir().join("acrux_doctest_audio");
/// let written = write_test_campaign_audio(&dir)?;
/// assert!(written.iter().any(|path| path.ends_with("assets/audio/ui_click.wav")));
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn write_test_campaign_audio(campaign_dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let audio_dir = campaign_dir.join("assets").join("audio");
    std::fs::create_dir_all(&audio_dir)?;

    let mut written = Vec::with_capacity(TEST_CLIPS.len());
    for (seed, (name, synth, peak)) in (1u32..).zip(TEST_CLIPS) {
        let path = audio_dir.join(format!("{name}.wav"));
        let samples = to_pcm16(&synthesize(synth, seed), peak);
        std::fs::write(
            &path,
            encode_wav_pcm16_mono(TEST_AUDIO_SAMPLE_RATE, &samples),
        )?;
        written.push(path);
    }
    Ok(written)
}

fn sample_count(secs: f32) -> usize {
    (secs * TEST_AUDIO_SAMPLE_RATE as f32) as usize
}

fn seconds(index: usize) -> f32 {
    index as f32 / TEST_AUDIO_SAMPLE_RATE as f32
}

/// Linear attack and release ramp that is zero at both ends of `[0, len]`.
fn envelope(t: f32, len: f32, ramp: f32) -> f32 {
    (t / ramp).min((len - t) / ramp).clamp(0.0, 1.0)
}

/// Low-passed xorshift noise in `[-1, 1]`.
fn noise(seed: u32, count: usize, smoothing: f32) -> Vec<f32> {
    let mut state = seed.wrapping_mul(0x9E37_79B9) | 1;
    let mut held = 0.0;
    (0..count)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let white = (state as f32 / u32::MAX as f32) * 2.0 - 1.0;
            held += smoothing * (white - held);
            held
        })
        .collect()
}

/// Renders a recipe to unnormalized floating-point samples.
fn synthesize(synth: Synth, seed: u32) -> Vec<f32> {
    match synth {
        Synth::Melody { notes, note_secs } => notes
            .iter()
            .flat_map(|&hz| {
                (0..sample_count(note_secs)).map(move |i| {
                    let t = seconds(i);
                    let tone = (TAU * hz * t).sin() + 0.3 * (TAU * hz * 2.0 * t).sin();
                    tone * envelope(t, note_secs, 0.08)
                })
            })
            .collect(),
        Synth::Wind { secs, smoothing } => {
            // Generate extra tail and cross-fade it into the head to hide the seam.
            let (len, fade) = (sample_count(secs), sample_count(0.4));
            let raw = noise(seed, len + fade, smoothing);
            let (body, tail) = raw.split_at(len);
            body.iter()
                .enumerate()
                .map(|(i, &head)| {
                    let blend = (i as f32 / fade as f32).min(1.0);
                    let wrapped = tail.get(i).copied().unwrap_or(0.0);
                    let sample = head * blend + wrapped * (1.0 - blend);
                    sample * (0.75 + 0.25 * (TAU * seconds(i) / secs).sin())
                })
                .collect()
        }
        Synth::Drips { secs, starts } => (0..sample_count(secs))
            .map(|i| {
                let t = seconds(i);
                starts
                    .iter()
                    .filter(|&&start| t >= start && t < start + 0.25)
                    .map(|&start| {
                        let age = t - start;
                        let hz = 900.0 + 1600.0 * age;
                        (TAU * hz * age).sin() * (-age * 22.0).exp() * envelope(age, 0.25, 0.005)
                    })
                    .sum()
            })
            .collect(),
        Synth::Sweep {
            from_hz,
            to_hz,
            secs,
        } => (0..sample_count(secs))
            .map(|i| {
                let t = seconds(i);
                // Phase is the integral of the linearly changing frequency.
                let phase = TAU * (from_hz * t + (to_hz - from_hz) * t * t / (2.0 * secs));
                phase.sin() * envelope(t, secs, secs * 0.2)
            })
            .collect(),
        Synth::Thud { secs, smoothing } => noise(seed, sample_count(secs), smoothing)
            .into_iter()
            .enumerate()
            .map(|(i, sample)| {
                let t = seconds(i);
                sample * (-t * 5.0 / secs).exp() * envelope(t, secs, 0.004)
            })
            .collect(),
    }
}

/// Normalizes `samples` so the loudest one reaches `peak` of full scale.
fn to_pcm16(samples: &[f32], peak: f32) -> Vec<i16> {
    let loudest = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
    if loudest <= f32::EPSILON {
        return vec![0; samples.len()];
    }
    let gain = peak.clamp(0.0, 1.0) * f32::from(i16::MAX) / loudest;
    samples.iter().map(|s| (s * gain) as i16).collect()
}
