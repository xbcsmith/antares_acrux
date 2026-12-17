// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Acrux Bevy `0.20` 3D client executable.
//!
//! Loads a campaign directory (defaulting to `data/test_campaign`), validates
//! models and areas through `acrux-sdk`, and plays either an outdoor heightmap
//! area or a Wave Function Collapse `.glb` dungeon with a controllable party,
//! Third-Person and Isometric cameras, and the exploration HUD.

use acrux_client::area_loader::{ActiveCampaign, AreaActorEntity, WfcPieceEntity};
use acrux_client::headless::{headless_app, verify};
use acrux_client::party::PartySpawnState;
use acrux_client::screens::{
    PlayerPreferences, PreferencesPath, SaveDirectory, ScreensPlugin, ShowTitle,
    default_preferences_path, default_save_dir,
};
use acrux_client::session::{InteractableEntity, PartyAvatar};
use acrux_client::terrain_render::{TerrainChunkEntity, TerrainScatterProp};
use acrux_client::{
    AcruxPhase1Plugin, AcruxPhase2Plugin, AcruxPhase3Plugin, AcruxPhase4Plugin, AcruxPhase7Plugin,
};
use acrux_domain::types::{ContentId, WorldPos};
use acrux_sdk::{ContentDatabase, Validator};
use avian3d::prelude::{Collider, PhysicsPlugins};
use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, TaskPoolBuilder};
use clap::Parser;
use std::path::PathBuf;
use std::process::ExitCode;

/// Command-line options for the Acrux 3D client.
#[derive(Parser, Debug)]
#[command(name = "acrux-client", about = "Acrux 3D CRPG Client")]
struct CliArgs {
    /// Path to the campaign directory containing `campaign.ron`.
    #[arg(long, default_value = "data/test_campaign")]
    campaign: PathBuf,
    /// Optional area identifier to load instead of the campaign starting area.
    #[arg(long)]
    area: Option<String>,
    /// Optional party position `x,y,z` in meters, overriding the area's spawn
    /// waypoint. The Campaign Builder's "Playtest From Cursor" passes it.
    #[arg(long, value_parser = parse_spawn, allow_hyphen_values = true)]
    spawn: Option<WorldPos>,
    /// Optional outdoor chunk streaming radius override (`1` = `3x3`, `2` = `5x5`).
    #[arg(long)]
    stream_radius: Option<u32>,
    /// Directory for save games. Defaults to a per-user data directory.
    #[arg(long)]
    save_dir: Option<PathBuf>,
    /// Run a headless startup verification without opening a window and exit.
    #[arg(long)]
    headless_verify: bool,
}

/// Parses `x,y,z` in meters.
fn parse_spawn(text: &str) -> Result<WorldPos, String> {
    let parts: Vec<f32> = text
        .split(',')
        .map(|part| part.trim().parse())
        .collect::<Result<_, _>>()
        .map_err(|e| format!("expected x,y,z: {e}"))?;
    match parts[..] {
        [x, y, z] if parts.iter().all(|v| v.is_finite()) => Ok(WorldPos::from_xyz(x, y, z)),
        _ => Err("expected three finite numbers: x,y,z".to_string()),
    }
}

fn run_headless_verify(active_campaign: ActiveCampaign) -> ExitCode {
    let area_id = active_campaign.active_area_id.clone();
    let mut app = headless_app(active_campaign);
    let report = match verify(&mut app) {
        Ok(report) => report,
        Err(err) => {
            eprintln!("Headless verification failed for area '{area_id}': {err}.");
            return ExitCode::FAILURE;
        }
    };

    let chunks = app
        .world_mut()
        .query::<(&TerrainChunkEntity, &Collider)>()
        .iter(app.world())
        .count();
    let scatter = app
        .world_mut()
        .query::<&TerrainScatterProp>()
        .iter(app.world())
        .count();
    let wfc_pieces = app
        .world_mut()
        .query::<(&WfcPieceEntity, &Collider)>()
        .iter(app.world())
        .count();
    let actors = app
        .world_mut()
        .query::<&AreaActorEntity>()
        .iter(app.world())
        .count();
    let party = app
        .world_mut()
        .query::<&PartyAvatar>()
        .iter(app.world())
        .count();
    let interactables = app
        .world_mut()
        .query::<&InteractableEntity>()
        .iter(app.world())
        .count();

    println!(
        "Headless verification succeeded for area '{area_id}': {chunks} terrain chunks, \
         {scatter} scatter props, {wfc_pieces} WFC pieces, {actors} animated actors, \
         {party} party members, {interactables} interactables."
    );
    println!(
        "Navigation: {} NavMesh tiles; {} AI actors moved (at least {:.1} m); a {:.1} m \
         party order brought {} companions along (widest gap {:.1} m).",
        report.tiles,
        report.moving_actors,
        report.least_actor_travel_m,
        report.order_distance_m,
        report.companions,
        report.widest_gap_m
    );
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args = CliArgs::parse();

    // Pre-initialize IoTaskPool with a 32 MiB stack to safely parse large GLTF JSON trees.
    let _pool = IoTaskPool::get_or_init(|| {
        TaskPoolBuilder::new()
            .stack_size(32 * 1024 * 1024)
            .thread_name("acrux-io".to_string())
            .build()
    });

    let campaign_root = match std::fs::canonicalize(&args.campaign) {
        Ok(path) => path,
        Err(err) => {
            eprintln!(
                "Failed to resolve campaign directory '{}': {err}",
                args.campaign.display()
            );
            return ExitCode::FAILURE;
        }
    };

    let db = match ContentDatabase::load_campaign(&campaign_root) {
        Ok(db) => db,
        Err(err) => {
            eprintln!("Failed to load campaign: {err}");
            return ExitCode::FAILURE;
        }
    };

    let findings = Validator::new(&db).validate_all();
    if Validator::has_errors(&findings) {
        for finding in &findings {
            eprintln!("[{}] {finding}", finding.severity());
        }
        return ExitCode::FAILURE;
    }

    let area_override = match args.area {
        Some(raw) => match ContentId::new(raw) {
            Ok(id) => Some(id),
            Err(err) => {
                eprintln!("Invalid --area identifier: {err}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };

    let active_campaign = match ActiveCampaign::new(db, area_override, args.stream_radius) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("{err}");
            return ExitCode::FAILURE;
        }
    };

    if args.headless_verify {
        return run_headless_verify(active_campaign);
    }

    let asset_root_str = campaign_root.to_string_lossy().into_owned();
    let preferences_path = default_preferences_path();
    let prefs = preferences_path
        .as_deref()
        .map_or_else(PlayerPreferences::default, PlayerPreferences::load);
    let display = prefs.display;
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: asset_root_str,
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Acrux".to_string(),
                    mode: if display.fullscreen {
                        bevy::window::WindowMode::BorderlessFullscreen(
                            bevy::window::MonitorSelection::Primary,
                        )
                    } else {
                        bevy::window::WindowMode::Windowed
                    },
                    resolution: (display.width, display.height).into(),
                    ..default()
                }),
                ..default()
            }),
    );
    app.insert_resource(prefs);
    if let Some(path) = preferences_path {
        app.insert_resource(PreferencesPath(path));
    }
    app.add_plugins(PhysicsPlugins::default());
    app.insert_resource(active_campaign);
    app.insert_resource(PartySpawnState::with_spawn_point(args.spawn));
    app.insert_resource(SaveDirectory(
        args.save_dir
            .unwrap_or_else(|| default_save_dir(&campaign_root)),
    ));
    app.add_plugins((
        AcruxPhase1Plugin,
        AcruxPhase2Plugin,
        AcruxPhase3Plugin,
        AcruxPhase4Plugin,
        AcruxPhase7Plugin,
    ));
    app.add_plugins(ScreensPlugin);
    // Play starts on the title screen.
    app.insert_resource(ShowTitle);
    app.add_plugins((
        acrux_client::dialogue::DialoguePlugin,
        acrux_client::banter::BanterPlugin,
    ));
    app.run();

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_spawn_accepts_only_three_finite_numbers() {
        let cases = [
            ("1,2,3", Some([1.0, 2.0, 3.0])),
            ("-4.5, 0, -2", Some([-4.5, 0.0, -2.0])),
            ("1,2", None),
            ("1,2,nan", None),
            ("a,b,c", None),
        ];
        for (text, expected) in cases {
            assert_eq!(
                parse_spawn(text).ok().map(|p| p.to_array()),
                expected,
                "{text:?}"
            );
        }
    }
}
