// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Acrux Bevy `0.20` 3D client executable.
//!
//! Loads a campaign directory (defaulting to `data/test_campaign`), validates
//! models and areas through `acrux-sdk`, and plays either an outdoor heightmap
//! area or a Wave Function Collapse `.glb` dungeon with a controllable party,
//! Third-Person and Isometric cameras, and the exploration HUD.

use acrux_client::area_loader::{ActiveCampaign, AreaActorEntity, WfcPieceEntity};
use acrux_client::session::{InteractableEntity, PartyAvatar};
use acrux_client::terrain_render::{TerrainChunkEntity, TerrainScatterProp};
use acrux_client::{AcruxPhase1Plugin, AcruxPhase2Plugin};
use acrux_domain::types::ContentId;
use acrux_sdk::{ContentDatabase, Validator};
use avian3d::prelude::{Collider, PhysicsPlugins};
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::tasks::{IoTaskPool, TaskPoolBuilder};
use bevy::time::TimeUpdateStrategy;
use bevy::world_serialization::WorldAsset;
use clap::Parser;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

/// Frames simulated by `--headless-verify`, enough for physics and the party.
const HEADLESS_VERIFY_FRAMES: u32 = 60;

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

fn run_headless_verify(active_campaign: ActiveCampaign) -> ExitCode {
    let area_id = active_campaign.active_area_id.clone();
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        bevy::input::InputPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::default(),
    ));
    // Handles are requested but nothing is decoded without the GLTF loader.
    app.init_asset::<WorldAsset>().init_asset::<Gltf>();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
        16,
    )));
    app.insert_resource(active_campaign);
    app.add_plugins((AcruxPhase1Plugin, AcruxPhase2Plugin));
    app.finish();
    app.cleanup();

    for _ in 0..HEADLESS_VERIFY_FRAMES {
        app.update();
    }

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

    if party == 0 {
        eprintln!("Headless verification failed for area '{area_id}': no party spawned.");
        return ExitCode::FAILURE;
    }
    println!(
        "Headless verification succeeded for area '{area_id}': {chunks} terrain chunks, \
         {scatter} scatter props, {wfc_pieces} WFC pieces, {actors} animated actors, \
         {party} party members, {interactables} interactables."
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
    app.add_plugins((AcruxPhase1Plugin, AcruxPhase2Plugin));
    app.run();

    ExitCode::SUCCESS
}
