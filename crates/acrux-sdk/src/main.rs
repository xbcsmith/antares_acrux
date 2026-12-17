// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Binary entry point for the Acrux SDK campaign editor.

use acrux_sdk::editor::workspace::{CONFIG_FILE, Overrides, Workspace};
use clap::Parser;
use std::path::PathBuf;

/// Visual campaign builder for Acrux.
///
/// Settings come from `sdk_config.yaml`, then `ACRUX_SDK_*` environment
/// variables, then these flags, each overriding the one before.
#[derive(Debug, Parser)]
#[command(name = "acrux-sdk", version)]
struct Cli {
    /// Settings file [env: ACRUX_SDK_CONFIG].
    #[arg(long)]
    config: Option<PathBuf>,
    /// Campaign directory to open [env: ACRUX_SDK_CAMPAIGN].
    #[arg(long)]
    campaign: Option<PathBuf>,
    /// acrux-client binary used for playtesting [env: ACRUX_SDK_CLIENT].
    #[arg(long)]
    client: Option<PathBuf>,
    /// Terrain preview radius in chunks, 0 to 2 [env: ACRUX_SDK_PREVIEW_RADIUS].
    #[arg(long)]
    preview_radius: Option<u32>,
    /// Interface zoom, 0.5 to 3.0 [env: ACRUX_SDK_UI_SCALE].
    #[arg(long)]
    ui_scale: Option<f32>,
    /// Tab to start on, by title (for example "Areas").
    #[arg(long)]
    tab: Option<String>,
}

/// `./sdk_config.yaml` if present, else the per-user configuration file.
fn default_config() -> PathBuf {
    let local = PathBuf::from(CONFIG_FILE);
    if local.is_file() {
        return local;
    }
    dirs::config_dir()
        .map(|dir| dir.join("acrux").join(CONFIG_FILE))
        .unwrap_or(local)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let flags = Overrides {
        campaign: cli.campaign,
        client_path: cli.client,
        preview_radius_chunks: cli.preview_radius,
        ui_scale: cli.ui_scale,
    };
    let workspace = Workspace::resolve(
        cli.config.as_deref(),
        &default_config(),
        |name| std::env::var(name).ok(),
        flags,
    )?;
    acrux_sdk::gui::run(workspace, cli.tab.as_deref())?;
    Ok(())
}
