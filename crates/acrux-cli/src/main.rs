// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Command-line tool for Acrux campaign validation and asset tooling.

use acrux_sdk::{
    ContentDatabase, Severity, Validator, write_test_campaign_audio, write_test_campaign_glbs,
};
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Acrux campaign tooling and validation CLI.
#[derive(Parser, Debug)]
#[command(
    name = "acrux-cli",
    version,
    about = "Acrux campaign tooling and validator"
)]
struct Cli {
    /// Top-level command group.
    #[command(subcommand)]
    command: Commands,
}

/// Top-level CLI command groups.
#[derive(Subcommand, Debug)]
enum Commands {
    /// Campaign validation and fixture asset operations.
    Campaign {
        /// Campaign subcommand to execute.
        #[command(subcommand)]
        action: CampaignAction,
    },
}

/// Operations under `acrux-cli campaign`.
#[derive(Subcommand, Debug)]
enum CampaignAction {
    /// Load and validate all RON manifests, `.glb` assets, and area cross-references.
    Validate {
        /// Path to the campaign root directory containing `campaign.ron`.
        path: PathBuf,
    },
    /// Generate all deterministic `.glb` fixture models for a test campaign.
    GenerateTestGlbs {
        /// Path to the campaign root directory (writes into `<PATH>/assets/models/`).
        path: PathBuf,
    },
    /// Generate all deterministic `.wav` fixture clips for a test campaign.
    GenerateTestAudio {
        /// Path to the campaign root directory (writes into `<PATH>/assets/audio/`).
        path: PathBuf,
    },
}

fn run_validate(path: &Path) -> ExitCode {
    let db = match ContentDatabase::load_campaign(path) {
        Ok(db) => db,
        Err(err) => {
            eprintln!(
                "[ERROR] Failed to load campaign '{}': {err}",
                path.display()
            );
            return ExitCode::FAILURE;
        }
    };

    let findings = Validator::new(&db).validate_all();
    for finding in &findings {
        let severity = finding.severity();
        if Validator::has_errors(std::slice::from_ref(finding)) {
            eprintln!("[{severity}] {finding}");
        } else {
            println!("[{severity}] {finding}");
        }
    }

    if Validator::has_errors(&findings) {
        eprintln!(
            "Campaign '{}' validation failed with {} finding(s).",
            db.metadata.id,
            findings.len()
        );
        ExitCode::FAILURE
    } else {
        let warnings = findings
            .iter()
            .filter(|f| f.severity() == Severity::Warning)
            .count();
        println!(
            "Campaign '{}' validated successfully ({} models, {} areas, {} party member(s), \
             {} audio clip(s), 0 errors, {warnings} warning(s)).",
            db.metadata.id,
            db.models.len(),
            db.areas.len(),
            db.party.as_ref().map_or(0, |party| party.members.len()),
            db.audio.clips.len()
        );
        ExitCode::SUCCESS
    }
}

/// Reports the outcome of a fixture generator that writes `kind` files under `path`.
fn report_generated(kind: &str, path: &Path, result: std::io::Result<Vec<PathBuf>>) -> ExitCode {
    match result {
        Ok(paths) => {
            println!(
                "Generated {} {kind} file(s) under '{}':",
                paths.len(),
                path.display()
            );
            for file in paths {
                println!("  {}", file.display());
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!(
                "[ERROR] Failed to generate test {kind} files under '{}': {err}",
                path.display()
            );
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Campaign { action } => match action {
            CampaignAction::Validate { path } => run_validate(&path),
            CampaignAction::GenerateTestGlbs { path } => {
                report_generated(".glb", &path, write_test_campaign_glbs(&path))
            }
            CampaignAction::GenerateTestAudio { path } => {
                report_generated(".wav", &path, write_test_campaign_audio(&path))
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_parses_generate_test_audio() {
        let cli = Cli::try_parse_from(["acrux-cli", "campaign", "generate-test-audio", "dir"]);
        assert!(matches!(
            cli.map(|c| c.command),
            Ok(Commands::Campaign {
                action: CampaignAction::GenerateTestAudio { path }
            }) if path == Path::new("dir")
        ));
    }

    #[test]
    fn test_cli_rejects_generate_test_audio_without_path() {
        assert!(Cli::try_parse_from(["acrux-cli", "campaign", "generate-test-audio"]).is_err());
    }
}
