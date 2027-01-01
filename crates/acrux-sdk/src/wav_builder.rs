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
    /// Inharmonic metallic clang/ricochet with initial noise strike.
    Metallic {
        base_hz: f32,
        secs: f32,
        pitch_bend: f32,
        strike_amp: f32,
        body_mix: f32,
    },
    /// Airy whoosh combining filtered noise swell and frequency sweep.
    Whoosh {
        from_hz: f32,
        to_hz: f32,
        secs: f32,
        smoothing: f32,
        tone_mix: f32,
    },
    /// Punchy impact combining rapid low pitch drop and decaying noise crunch.
    Impact {
        from_hz: f32,
        to_hz: f32,
        secs: f32,
        smoothing: f32,
        noise_mix: f32,
    },
    /// Mechanical creak with an opening latch click and optional discovery chime.
    Creak {
        from_hz: f32,
        to_hz: f32,
        secs: f32,
        latch_hz: f32,
        chime_hz: Option<f32>,
    },
    /// Grinding low stone rumble paired with a mysterious minor chime.
    SecretPassage { secs: f32 },
    /// Ascending overlapping bell/chime arpeggio for healing effects.
    HealChime { notes: &'static [f32], secs: f32 },
    /// Magical cast sweep with fifth harmonic and shimmer vibrato.
    SpellCast { from_hz: f32, to_hz: f32, secs: f32 },
    /// Arcane impact burst with noise flash, shockwave sweep, and ring.
    SpellHit { secs: f32 },
    /// Sputtering descending magical misfire.
    SpellFizzle { secs: f32 },
    /// Rhythmic battle theme melody with percussive bass pulse.
    BattleMelody {
        notes: &'static [f32],
        note_secs: f32,
    },
    /// Somber looping dirge with low octave undertone.
    Dirge {
        notes: &'static [f32],
        note_secs: f32,
    },
    /// One-shot descending defeat sting ending on a low minor dyad.
    DefeatSting,
    /// One-shot ascending brass-like fanfare ending on a held major chord.
    Fanfare,
}

const fn sweep(from_hz: f32, to_hz: f32, secs: f32) -> Synth {
    Synth::Sweep {
        from_hz,
        to_hz,
        secs,
    }
}

/// Fixture clips as `(file stem, recipe, peak amplitude)`.
const TEST_CLIPS: [(&str, Synth, f32); 32] = [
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
    (
        "exploration_theme",
        Synth::Melody {
            notes: &[293.66, 369.99, 440.0, 587.33, 493.88, 440.0, 392.0, 329.63],
            note_secs: 0.45,
        },
        0.35,
    ),
    (
        "combat_theme",
        Synth::BattleMelody {
            notes: &[
                146.83, 146.83, 220.0, 174.61, 146.83, 196.0, 220.0, 261.63, 220.0, 196.0, 174.61,
                164.81,
            ],
            note_secs: 0.25,
        },
        0.42,
    ),
    (
        "defeat_music",
        Synth::Dirge {
            notes: &[196.0, 174.61, 155.56, 130.81],
            note_secs: 0.8,
        },
        0.38,
    ),
    ("victory_fanfare", Synth::Fanfare, 0.45),
    ("defeat_sound", Synth::DefeatSting, 0.50),
    (
        "combat_hit",
        Synth::Impact {
            from_hz: 190.0,
            to_hz: 52.0,
            secs: 0.25,
            smoothing: 0.22,
            noise_mix: 0.75,
        },
        0.65,
    ),
    (
        "combat_miss",
        Synth::Whoosh {
            from_hz: 440.0,
            to_hz: 130.0,
            secs: 0.24,
            smoothing: 0.20,
            tone_mix: 0.25,
        },
        0.50,
    ),
    (
        "combat_heal",
        Synth::HealChime {
            notes: &[523.25, 659.25, 783.99, 987.77, 1046.50],
            secs: 0.78,
        },
        0.45,
    ),
    (
        "shield_block",
        Synth::Metallic {
            base_hz: 360.0,
            secs: 0.34,
            pitch_bend: -80.0,
            strike_amp: 1.0,
            body_mix: 0.45,
        },
        0.65,
    ),
    (
        "arrow_hit",
        Synth::Impact {
            from_hz: 340.0,
            to_hz: 90.0,
            secs: 0.16,
            smoothing: 0.38,
            noise_mix: 0.65,
        },
        0.55,
    ),
    (
        "arrow_hit_metal",
        Synth::Metallic {
            base_hz: 1220.0,
            secs: 0.38,
            pitch_bend: 260.0,
            strike_amp: 0.75,
            body_mix: 0.0,
        },
        0.55,
    ),
    (
        "arrow_miss",
        Synth::Whoosh {
            from_hz: 1700.0,
            to_hz: 650.0,
            secs: 0.18,
            smoothing: 0.45,
            tone_mix: 0.35,
        },
        0.45,
    ),
    (
        "spell_cast",
        Synth::SpellCast {
            from_hz: 260.0,
            to_hz: 1040.0,
            secs: 0.55,
        },
        0.48,
    ),
    ("spell_hit", Synth::SpellHit { secs: 0.42 }, 0.58),
    ("spell_fizzle", Synth::SpellFizzle { secs: 0.48 }, 0.45),
    (
        "door_open",
        Synth::Creak {
            from_hz: 115.0,
            to_hz: 175.0,
            secs: 0.65,
            latch_hz: 520.0,
            chime_hz: None,
        },
        0.55,
    ),
    (
        "chest_open",
        Synth::Creak {
            from_hz: 230.0,
            to_hz: 360.0,
            secs: 0.55,
            latch_hz: 980.0,
            chime_hz: Some(659.25),
        },
        0.50,
    ),
    ("secret_passage", Synth::SecretPassage { secs: 0.90 }, 0.50),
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
        Synth::Metallic {
            base_hz,
            secs,
            pitch_bend,
            strike_amp,
            body_mix,
        } => synth_metallic(seed, base_hz, secs, pitch_bend, strike_amp, body_mix),
        Synth::Whoosh {
            from_hz,
            to_hz,
            secs,
            smoothing,
            tone_mix,
        } => synth_whoosh(seed, from_hz, to_hz, secs, smoothing, tone_mix),
        Synth::Impact {
            from_hz,
            to_hz,
            secs,
            smoothing,
            noise_mix,
        } => synth_impact(seed, from_hz, to_hz, secs, smoothing, noise_mix),
        Synth::Creak {
            from_hz,
            to_hz,
            secs,
            latch_hz,
            chime_hz,
        } => synth_creak(seed, from_hz, to_hz, secs, latch_hz, chime_hz),
        Synth::SecretPassage { secs } => synth_secret_passage(seed, secs),
        Synth::HealChime { notes, secs } => synth_heal_chime(notes, secs),
        Synth::SpellCast {
            from_hz,
            to_hz,
            secs,
        } => synth_spell_cast(from_hz, to_hz, secs),
        Synth::SpellHit { secs } => synth_spell_hit(seed, secs),
        Synth::SpellFizzle { secs } => synth_spell_fizzle(seed, secs),
        Synth::BattleMelody { notes, note_secs } => synth_battle_melody(notes, note_secs),
        Synth::Dirge { notes, note_secs } => synth_dirge(notes, note_secs),
        Synth::DefeatSting => synth_defeat_sting(),
        Synth::Fanfare => synth_fanfare(),
    }
}

fn synth_metallic(
    seed: u32,
    base_hz: f32,
    secs: f32,
    pitch_bend: f32,
    strike_amp: f32,
    body_mix: f32,
) -> Vec<f32> {
    const RATIOS: [(f32, f32, f32); 5] = [
        (1.0, 1.0, 6.0),
        (1.56, 0.70, 9.0),
        (2.24, 0.50, 13.0),
        (2.92, 0.35, 18.0),
        (3.71, 0.20, 24.0),
    ];
    let count = sample_count(secs);
    let strike_noise = noise(seed, count, 0.55);
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let bend = base_hz + pitch_bend * (-t * 25.0).exp();
            let ring: f32 = RATIOS
                .iter()
                .map(|&(ratio, amp, decay)| {
                    (TAU * bend * ratio * t).sin() * amp * (-t * decay).exp()
                })
                .sum();
            let body = (TAU * (base_hz * 0.5) * t).sin() * (-t * 14.0).exp() * body_mix;
            let strike = strike_noise[i] * (-t * 95.0).exp() * strike_amp;
            (ring + body + strike) * envelope(t, secs, 0.002)
        })
        .collect()
}

fn synth_whoosh(
    seed: u32,
    from_hz: f32,
    to_hz: f32,
    secs: f32,
    smoothing: f32,
    tone_mix: f32,
) -> Vec<f32> {
    let count = sample_count(secs);
    let raw_noise = noise(seed, count, smoothing);
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let phase = TAU * (from_hz * t + (to_hz - from_hz) * t * t / (2.0 * secs));
            let env = envelope(t, secs, secs * 0.38);
            (raw_noise[i] + tone_mix * phase.sin()) * env
        })
        .collect()
}

fn synth_impact(
    seed: u32,
    from_hz: f32,
    to_hz: f32,
    secs: f32,
    smoothing: f32,
    noise_mix: f32,
) -> Vec<f32> {
    let count = sample_count(secs);
    let raw_noise = noise(seed, count, smoothing);
    let drop_secs = secs * 0.45;
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let freq = to_hz + (from_hz - to_hz) * (-t / drop_secs.max(0.01)).exp();
            let thump = (TAU * freq * t).sin() * (-t * 16.0).exp();
            let crunch = raw_noise[i] * (-t * 6.0 / secs).exp() * noise_mix;
            (thump + crunch) * envelope(t, secs, 0.003)
        })
        .collect()
}

fn synth_creak(
    seed: u32,
    from_hz: f32,
    to_hz: f32,
    secs: f32,
    latch_hz: f32,
    chime_hz: Option<f32>,
) -> Vec<f32> {
    let count = sample_count(secs);
    let raw_noise = noise(seed, count, 0.30);
    let creak_end = if chime_hz.is_some() {
        secs * 0.72
    } else {
        secs
    };
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let latch = if t < 0.06 {
                ((TAU * latch_hz * t).sin() + raw_noise[i] * 0.6) * (-t * 70.0).exp()
            } else {
                0.0
            };
            let creak = if t >= 0.04 && t <= creak_end {
                let ct = t - 0.04;
                let clen = creak_end - 0.04;
                let frac = (ct / clen).clamp(0.0, 1.0);
                let hz = from_hz + (to_hz - from_hz) * frac;
                let flutter = 0.65 + 0.35 * (TAU * 16.0 * ct).sin();
                let tone = (TAU * hz * ct + 0.8 * (TAU * 14.0 * ct).sin()).sin()
                    + 0.4 * (TAU * hz * 2.0 * ct).sin();
                (tone * 0.55 + raw_noise[i] * 0.25) * flutter * envelope(ct, clen, 0.04)
            } else {
                0.0
            };
            let chime = match chime_hz {
                Some(hz) if t >= creak_end - 0.08 => {
                    let st = t - (creak_end - 0.08);
                    let slen = secs - (creak_end - 0.08);
                    ((TAU * hz * st).sin() + 0.4 * (TAU * hz * 1.5 * st).sin())
                        * (-st * 7.0).exp()
                        * envelope(st, slen, 0.01)
                }
                _ => 0.0,
            };
            (latch + creak + chime) * envelope(t, secs, 0.004)
        })
        .collect()
}

fn synth_secret_passage(seed: u32, secs: f32) -> Vec<f32> {
    const CHIME: [f32; 3] = [392.0, 466.16, 587.33];
    let count = sample_count(secs);
    let rumble_noise = noise(seed, count, 0.06);
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let sub_hz = 58.0 - 12.0 * (t / secs);
            let rumble =
                (rumble_noise[i] * 1.6 + 0.4 * (TAU * sub_hz * t).sin()) * envelope(t, secs, 0.12);
            let chime: f32 = CHIME
                .iter()
                .enumerate()
                .filter_map(|(idx, &hz)| {
                    let start = 0.08 + idx as f32 * 0.18;
                    if t < start {
                        return None;
                    }
                    let age = t - start;
                    Some(
                        ((TAU * hz * age).sin() + 0.3 * (TAU * hz * 2.0 * age).sin())
                            * (-age * 5.0).exp()
                            * 0.45,
                    )
                })
                .sum();
            (rumble + chime) * envelope(t, secs, 0.01)
        })
        .collect()
}

fn synth_heal_chime(notes: &[f32], secs: f32) -> Vec<f32> {
    let count = sample_count(secs);
    let step = (secs * 0.55) / notes.len().max(1) as f32;
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let sum: f32 = notes
                .iter()
                .enumerate()
                .filter_map(|(idx, &hz)| {
                    let start = idx as f32 * step;
                    if t < start {
                        return None;
                    }
                    let age = t - start;
                    let vibrato = 1.0 + 0.004 * (TAU * 6.0 * age).sin();
                    let tone =
                        (TAU * hz * vibrato * age).sin() + 0.35 * (TAU * hz * 2.0 * age).sin();
                    Some(tone * (-age * 4.5).exp() * envelope(age, secs - start, 0.012))
                })
                .sum();
            sum * envelope(t, secs, 0.01)
        })
        .collect()
}

fn synth_spell_cast(from_hz: f32, to_hz: f32, secs: f32) -> Vec<f32> {
    (0..sample_count(secs))
        .map(|i| {
            let t = seconds(i);
            let base_phase = TAU * (from_hz * t + (to_hz - from_hz) * t * t / (2.0 * secs));
            let shimmer = (TAU * 18.0 * t).sin() * 0.25 + 0.75;
            let tone = base_phase.sin()
                + 0.45 * (base_phase * 1.5).sin()
                + 0.25 * (base_phase * 2.0).sin();
            tone * shimmer * envelope(t, secs, secs * 0.18)
        })
        .collect()
}

fn synth_spell_hit(seed: u32, secs: f32) -> Vec<f32> {
    let count = sample_count(secs);
    let burst_noise = noise(seed, count, 0.45);
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let sweep_hz = 150.0 + 630.0 * (-t * 10.0).exp();
            let shock = (TAU * sweep_hz * t).sin() * (-t * 8.5).exp();
            let ring = (TAU * 1174.66 * t).sin() * (-t * 11.0).exp() * 0.45;
            let burst = burst_noise[i] * (-t * 14.0).exp() * 0.85;
            (shock + ring + burst) * envelope(t, secs, 0.003)
        })
        .collect()
}

fn synth_spell_fizzle(seed: u32, secs: f32) -> Vec<f32> {
    let count = sample_count(secs);
    let crackle = noise(seed, count, 0.65);
    (0..count)
        .map(|i| {
            let t = seconds(i);
            let phase = TAU * (420.0 * t + (95.0 - 420.0) * t * t / (2.0 * secs));
            let gate = ((TAU * 21.0 * t).sin() * 0.5 + 0.5).powi(2);
            let tone = phase.sin() * gate * (-t * 3.5).exp();
            let hiss = crackle[i] * (-t * 4.5).exp() * 0.55;
            (tone + hiss) * envelope(t, secs, 0.015)
        })
        .collect()
}

fn synth_battle_melody(notes: &[f32], note_secs: f32) -> Vec<f32> {
    notes
        .iter()
        .enumerate()
        .flat_map(|(idx, &hz)| {
            let accent = if idx % 4 == 0 { 1.2 } else { 0.9 };
            (0..sample_count(note_secs)).map(move |i| {
                let t = seconds(i);
                let lead = (TAU * hz * t).sin()
                    + 0.45 * (TAU * hz * 2.0 * t).sin()
                    + 0.20 * (TAU * hz * 3.0 * t).sin();
                let bass = (TAU * (hz * 0.5) * t).sin() * (-t * 12.0).exp() * 0.7 * accent;
                (lead * 0.6 + bass) * envelope(t, note_secs, 0.025)
            })
        })
        .collect()
}

fn synth_dirge(notes: &[f32], note_secs: f32) -> Vec<f32> {
    notes
        .iter()
        .flat_map(|&hz| {
            (0..sample_count(note_secs)).map(move |i| {
                let t = seconds(i);
                let tone = (TAU * hz * t).sin()
                    + 0.45 * (TAU * (hz * 0.5) * t).sin()
                    + 0.15 * (TAU * hz * 2.0 * t).sin();
                tone * envelope(t, note_secs, 0.10)
            })
        })
        .collect()
}

fn synth_defeat_sting() -> Vec<f32> {
    const STEPS: [(f32, f32); 3] = [(220.0, 0.20), (196.0, 0.20), (146.83, 0.22)];
    let mut samples: Vec<f32> = STEPS
        .iter()
        .flat_map(|&(hz, dur)| {
            (0..sample_count(dur)).map(move |i| {
                let t = seconds(i);
                let tone = (TAU * hz * t).sin() + 0.35 * (TAU * (hz * 0.5) * t).sin();
                tone * envelope(t, dur, 0.02)
            })
        })
        .collect();
    let tail_secs = 0.50;
    samples.extend((0..sample_count(tail_secs)).map(|i| {
        let t = seconds(i);
        let chord = (TAU * 110.0 * t).sin()
            + 0.7 * (TAU * 130.81 * t).sin()
            + 0.5 * (TAU * 164.81 * t).sin();
        chord * (-t * 4.0).exp() * envelope(t, tail_secs, 0.015)
    }));
    samples
}

fn synth_fanfare() -> Vec<f32> {
    const ARPEGGIO: [(f32, f32); 4] = [
        (523.25, 0.14),
        (523.25, 0.14),
        (659.25, 0.14),
        (783.99, 0.18),
    ];
    let mut samples: Vec<f32> = ARPEGGIO
        .iter()
        .flat_map(|&(hz, dur)| {
            (0..sample_count(dur)).map(move |i| {
                let t = seconds(i);
                let brass = (TAU * hz * t).sin()
                    + 0.5 * (TAU * hz * 2.0 * t).sin()
                    + 0.25 * (TAU * hz * 3.0 * t).sin();
                brass * envelope(t, dur, 0.015)
            })
        })
        .collect();
    let chord_secs = 0.80;
    samples.extend((0..sample_count(chord_secs)).map(|i| {
        let t = seconds(i);
        let chord = [523.25_f32, 659.25, 783.99, 1046.50]
            .iter()
            .map(|&hz| (TAU * hz * t).sin() + 0.35 * (TAU * hz * 2.0 * t).sin())
            .sum::<f32>();
        chord * (-t * 2.4).exp() * envelope(t, chord_secs, 0.02)
    }));
    samples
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
