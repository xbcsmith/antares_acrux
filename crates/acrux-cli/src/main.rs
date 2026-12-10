// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Command-line tool for Acrux campaign validation and asset tooling.

use acrux_sdk::{
    CampaignPackager, CampaignSpec, ContentDatabase, Severity, Validator, init_campaign,
    write_test_campaign_audio, write_test_campaign_glbs,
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
    /// Scaffold a new playable campaign in an empty directory.
    Init {
        /// Directory to create.
        path: PathBuf,
        /// Campaign slug (`a-z`, `0-9`, `_`). Defaults to the directory name.
        #[arg(long)]
        id: Option<String>,
        /// Title. Defaults to the slug.
        #[arg(long)]
        name: Option<String>,
        /// Author name.
        #[arg(long, default_value = "")]
        author: String,
    },
    /// Load and validate all RON manifests, `.glb` assets, and area cross-references.
    Validate {
        /// Path to the campaign root directory containing `campaign.ron`.
        path: PathBuf,
        /// Also fail on warnings, for strict CI.
        #[arg(long)]
        deny_warnings: bool,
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
    /// Validate a campaign and archive it as a `.tar.gz` with a SHA-256 manifest.
    Package {
        /// Campaign root directory containing `campaign.ron`.
        path: PathBuf,
        /// Output archive path; must be outside the campaign directory.
        output: PathBuf,
    },
    /// Verify a campaign archive and unpack it into a campaigns directory.
    Install {
        /// Archive produced by `campaign package`.
        package: PathBuf,
        /// Directory that receives `<campaign_id>/`.
        campaigns_dir: PathBuf,
    },
}

/// Creates a campaign, deriving the slug and title from the directory name.
fn run_init(path: &Path, id: Option<String>, name: Option<String>, author: String) -> ExitCode {
    let id = id.unwrap_or_else(|| {
        path.file_name()
            .map(|n| n.to_string_lossy().replace('-', "_").to_lowercase())
            .unwrap_or_default()
    });
    let spec = CampaignSpec {
        name: name.unwrap_or_else(|| id.clone()),
        id,
        author,
    };
    match init_campaign(path, &spec) {
        Ok(files) => {
            println!(
                "Created campaign '{}' ({} files) in '{}'.",
                spec.id,
                files.len(),
                path.display()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!(
                "[ERROR] Failed to create a campaign in '{}': {err}",
                path.display()
            );
            ExitCode::FAILURE
        }
    }
}

fn run_validate(path: &Path, deny_warnings: bool) -> ExitCode {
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

    let denied = deny_warnings && !findings.is_empty();
    if Validator::has_errors(&findings) || denied {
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

/// Packages `path` into `output` unless validation reports errors.
fn run_package(path: &Path, output: &Path) -> ExitCode {
    if run_validate(path, false) != ExitCode::SUCCESS {
        eprintln!("[ERROR] Refusing to package an invalid campaign.");
        return ExitCode::FAILURE;
    }
    match CampaignPackager::default().package(path, output) {
        Ok(manifest) => {
            println!(
                "Packaged campaign '{}' ({} files) into '{}'.",
                manifest.campaign_id,
                manifest.files.len(),
                output.display()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("[ERROR] Failed to package '{}': {err}", path.display());
            ExitCode::FAILURE
        }
    }
}

/// Verifies and installs a campaign archive.
fn run_install(package: &Path, campaigns_dir: &Path) -> ExitCode {
    match CampaignPackager::default().install(package, campaigns_dir) {
        Ok(dir) => {
            println!("Installed campaign into '{}'.", dir.display());
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("[ERROR] Failed to install '{}': {err}", package.display());
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Campaign { action } => match action {
            CampaignAction::Init {
                path,
                id,
                name,
                author,
            } => run_init(&path, id, name, author),
            CampaignAction::Validate {
                path,
                deny_warnings,
            } => run_validate(&path, deny_warnings),
            CampaignAction::GenerateTestGlbs { path } => {
                report_generated(".glb", &path, write_test_campaign_glbs(&path))
            }
            CampaignAction::GenerateTestAudio { path } => {
                report_generated(".wav", &path, write_test_campaign_audio(&path))
            }
            CampaignAction::Package { path, output } => run_package(&path, &output),
            CampaignAction::Install {
                package,
                campaigns_dir,
            } => run_install(&package, &campaigns_dir),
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
    fn test_cli_parses_init_and_strict_validate() {
        let init = Cli::try_parse_from(["acrux-cli", "campaign", "init", "dir", "--id", "x"]);
        assert!(matches!(
            init.map(|c| c.command),
            Ok(Commands::Campaign { action: CampaignAction::Init { id: Some(id), .. } })
                if id == "x"
        ));
        let strict = Cli::try_parse_from([
            "acrux-cli",
            "campaign",
            "validate",
            "dir",
            "--deny-warnings",
        ]);
        assert!(matches!(
            strict.map(|c| c.command),
            Ok(Commands::Campaign {
                action: CampaignAction::Validate {
                    deny_warnings: true,
                    ..
                }
            })
        ));
    }

    #[test]
    fn test_cli_parses_package_and_install() {
        let package =
            Cli::try_parse_from(["acrux-cli", "campaign", "package", "dir", "out.tar.gz"]);
        assert!(matches!(
            package.map(|c| c.command),
            Ok(Commands::Campaign { action: CampaignAction::Package { output, .. } })
                if output == Path::new("out.tar.gz")
        ));
        let install =
            Cli::try_parse_from(["acrux-cli", "campaign", "install", "a.tar.gz", "camps"]);
        assert!(matches!(
            install.map(|c| c.command),
            Ok(Commands::Campaign { action: CampaignAction::Install { campaigns_dir, .. } })
                if campaigns_dir == Path::new("camps")
        ));
    }

    #[test]
    fn test_cli_rejects_generate_test_audio_without_path() {
        assert!(Cli::try_parse_from(["acrux-cli", "campaign", "generate-test-audio"]).is_err());
    }
}
