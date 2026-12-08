// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Acrux Bevy `0.20` 3D client executable.
//!
//! Loads a campaign directory (defaulting to `data/test_campaign`), validates
//! models and areas through `acrux-sdk`, and renders either an outdoor
//! heightmap area or a Wave Function Collapse `.glb` dungeon with animated
//! `.glb` characters.

use acrux_client::AcruxPhase1Plugin;
use acrux_client::area_loader::{ActiveCampaign, AreaActorEntity, WfcPieceEntity};
use acrux_client::terrain_render::{TerrainChunkEntity, TerrainFocus, TerrainScatterProp};
use acrux_domain::types::ContentId;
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
    /// Optional outdoor chunk streaming radius override (`1` = `3x3`, `2` = `5x5`).
    #[arg(long)]
    stream_radius: Option<u32>,
    /// Run a headless startup verification without opening a window and exit.
    #[arg(long)]
    headless_verify: bool,
}

fn spawn_overview_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        TerrainFocus,
        Transform::from_xyz(12.0, 14.0, 18.0).looking_at(Vec3::new(0.0, 2.0, 0.0), Vec3::Y),
    ));
}

fn run_headless_verify(active_campaign: ActiveCampaign) -> ExitCode {
    let area_id = active_campaign.active_area_id.clone();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(active_campaign);
    app.add_plugins(AcruxPhase1Plugin);
    app.add_systems(Startup, spawn_overview_camera);

    app.update();
    app.update();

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

    println!(
        "Headless verification succeeded for area '{area_id}': {chunks} terrain chunks, \
         {scatter} scatter props, {wfc_pieces} WFC pieces, {actors} animated actors."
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
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(AssetPlugin {
        file_path: asset_root_str,
        ..default()
    }));
    app.add_plugins(PhysicsPlugins::default());
    app.insert_resource(active_campaign);
    app.add_plugins(AcruxPhase1Plugin);
    app.add_systems(Startup, spawn_overview_camera);
    app.run();

    ExitCode::SUCCESS
}
