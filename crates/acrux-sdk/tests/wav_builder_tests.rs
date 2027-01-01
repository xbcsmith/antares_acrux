// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tests for the pure-Rust PCM16 mono `.wav` fixture generator.

use acrux_sdk::wav_builder::{
    TEST_AUDIO_SAMPLE_RATE, WAV_HEADER_LEN, encode_wav_pcm16_mono, write_test_campaign_audio,
};
use std::path::PathBuf;
use tempfile::TempDir;

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn assert_valid_wav(bytes: &[u8], sample_rate: u32) {
    assert!(bytes.len() >= WAV_HEADER_LEN);
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(u32_at(bytes, 4) as usize, bytes.len() - 8);
    assert_eq!(&bytes[8..16], b"WAVEfmt ");
    assert_eq!(u32_at(bytes, 16), 16);
    assert_eq!(u16_at(bytes, 20), 1, "PCM");
    assert_eq!(u16_at(bytes, 22), 1, "mono");
    assert_eq!(u32_at(bytes, 24), sample_rate);
    assert_eq!(u32_at(bytes, 28), sample_rate * 2);
    assert_eq!(u16_at(bytes, 32), 2);
    assert_eq!(u16_at(bytes, 34), 16);
    assert_eq!(&bytes[36..40], b"data");
    assert_eq!(u32_at(bytes, 40) as usize, bytes.len() - WAV_HEADER_LEN);
}

fn generate(dir: &TempDir) -> Vec<PathBuf> {
    match write_test_campaign_audio(dir.path()) {
        Ok(paths) => paths,
        Err(err) => panic!("generation failed: {err}"),
    }
}

fn read(path: &PathBuf) -> Vec<u8> {
    match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => panic!("failed to read {}: {err}", path.display()),
    }
}

#[test]
fn test_encode_wav_writes_header_and_little_endian_samples() {
    let bytes = encode_wav_pcm16_mono(8_000, &[1, -2]);
    assert_valid_wav(&bytes, 8_000);
    assert_eq!(&bytes[WAV_HEADER_LEN..], &[1, 0, 0xFE, 0xFF]);
}

#[test]
fn test_encode_wav_with_no_samples_is_header_only() {
    let bytes = encode_wav_pcm16_mono(8_000, &[]);
    assert_valid_wav(&bytes, 8_000);
    assert_eq!(bytes.len(), WAV_HEADER_LEN);
}

#[test]
fn test_write_test_campaign_audio_writes_small_audible_clips() {
    let Ok(tmp) = TempDir::new() else {
        panic!("failed to create temp dir");
    };
    let paths = generate(&tmp);
    assert_eq!(paths.len(), 32);
    for expected in [
        "arrow_hit.wav",
        "arrow_hit_metal.wav",
        "arrow_miss.wav",
        "chest_open.wav",
        "combat_heal.wav",
        "combat_hit.wav",
        "combat_miss.wav",
        "combat_theme.wav",
        "defeat_music.wav",
        "defeat_sound.wav",
        "door_open.wav",
        "exploration_theme.wav",
        "secret_passage.wav",
        "shield_block.wav",
        "spell_cast.wav",
        "spell_fizzle.wav",
        "spell_hit.wav",
        "victory_fanfare.wav",
    ] {
        assert!(
            paths
                .iter()
                .any(|p| p.file_name().is_some_and(|n| n == expected)),
            "missing generated clip {expected}"
        );
    }
    for path in &paths {
        let bytes = read(path);
        assert_valid_wav(&bytes, TEST_AUDIO_SAMPLE_RATE);
        assert!(bytes.len() < 128 * 1024, "{} is too large", path.display());
        assert!(
            bytes[WAV_HEADER_LEN..].iter().any(|&b| b != 0),
            "{} is silent",
            path.display()
        );
    }
}

#[test]
fn test_write_test_campaign_audio_is_deterministic_and_matches_fixtures() {
    let (Ok(first), Ok(second)) = (TempDir::new(), TempDir::new()) else {
        panic!("failed to create temp dirs");
    };
    let a = generate(&first);
    let b = generate(&second);
    let fixtures =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/assets/audio");
    for (pa, pb) in a.iter().zip(&b) {
        let bytes = read(pa);
        assert_eq!(bytes, read(pb), "{}", pa.display());
        let Some(name) = pa.file_name() else {
            panic!("generated path has no file name");
        };
        assert!(fixtures.join(name).is_file(), "missing fixture {name:?}");
    }
}

#[test]
fn test_write_test_campaign_audio_fails_when_target_is_a_file() {
    let Ok(file) = tempfile::NamedTempFile::new() else {
        panic!("failed to create temp file");
    };
    assert!(write_test_campaign_audio(file.path()).is_err());
}
