// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Bevy `0.20` 3D rendering client for Acrux.
//!
//! Provides Phase 1 procedural environment rendering and GLTF 2.0 asset plugins:
//! - [`terrain_render::TerrainRenderPlugin`]: chunked terrain streaming (`3x3`/`5x5`),
//!   `avian3d` colliders, WGSL triplanar PBR splatmap shader, GPU-instanced wind grass,
//!   `.glb` biome scatter, and day/night sky.
//! - [`gltf_avatar::GltfAvatarPlugin`]: `.glb` handle caching, child normalization nodes,
//!   skeletal `AnimationGraph` clip transitions, and bone-socket equipment attachments.
//! - [`area_loader::AreaLoaderPlugin`]: loads outdoor heightmap and WFC `.glb` dungeon
//!   areas from validated campaign directories.
//!
//! Phase 2 adds party play on top ([`AcruxPhase2Plugin`]):
//! - [`party::PartyPlugin`]: party avatars and the authoritative simulation bridge.
//! - [`camera::DualCameraPlugin`]: Third-Person and Isometric Tactical cameras.
//! - [`input::GameInputPlugin`]: lead switching, movement, and 3D picking.
//! - [`hud::HudPlugin`]: portraits, gold/time bar, minimap, and game log.
//! - [`audio::AudioPlugin`]: logical-ID music, ambience, and cues.
//!
//! Phase 3 adds navigation ([`AcruxPhase3Plugin`]): tiled NavMeshes baked from
//! the area's colliders and crowd steering for the party and ambient actors.
//!
//! Phase 4 adds tactical combat ([`AcruxPhase4Plugin`]): the movement ribbon,
//! ground decals, initiative ribbon, turn bar, overhead plates, and combat input.

/// Procedural actor skeletal animation and look-at target tracking.
pub mod actor_animator;
/// Cloth-wind, ground weathering, and snow material extension for procedural actors.
pub mod actor_material;
/// Ambient actor presentation, gait animation, and crowd agents.
pub mod actors;
/// Campaign area loading for outdoor heightmap and WFC `.glb` dungeon zones.
pub mod area_loader;
/// Logical-ID audio playback.
pub mod audio;
/// Exploration banter speech bubbles.
pub mod banter;
/// World-space building weathering, ground grime, and snow material extension.
pub mod building_material;
/// Third-Person and Isometric Tactical cameras.
pub mod camera;
/// Tactical combat visuals, HUD, and input.
pub mod combat;
mod combat_anim;
/// Dialogue panel, d20 roll overlay, and shot / reverse-shot camera.
pub mod dialogue;
/// Door swinging, collision, and navigation mesh exclusion.
pub mod doors;
mod event_log;
/// Connected-skeleton foliage wind material, procedural leaf atlas, and tree settings.
pub mod foliage_material;
/// GLTF 2.0 scene caching, normalization nodes, skeletal animations, and equipment sockets.
pub mod gltf_avatar;
/// GPU-instanced wind-swaying grass pipeline and blade mesh builder.
pub mod grass;
/// Headless application and gameplay verification.
pub mod headless;
/// Exploration HUD, minimap, and game log.
pub mod hud;
/// Keyboard, mouse, and 3D picking input.
pub mod input;
mod light_buff;
/// Terrain and physics backed movement queries for the simulation.
pub mod movement_world;
/// Live navigation queries and area-change tile resets.
pub mod navigation;
/// Party avatar spawning, simulation bridge, and animation sync.
pub mod party;
/// Procedural model mesh/material cache, visual attachment helper, and shader uniform sync.
pub mod procedural_models;
/// `bevy_egui` management screens: inventory, merchant, spellbook, inn, temple,
/// training, rest, containers, and the pause/save/load menu.
pub mod screens;
/// Shared gameplay resources, messages, components, and system ordering.
pub mod session;
/// Day/night sky gradient, sun lighting, and procedural celestial meshes.
pub mod sky;
/// Stronghold buildings, siege attackers, and roster avatars in the 3D world.
pub mod stronghold;
/// WGSL triplanar PBR terrain splatmap material extension.
pub mod terrain_material;
/// Chunked procedural terrain streaming, `avian3d` colliders, and biome scatter spawning.
pub mod terrain_render;
/// Shared pause-aware wind field clock, GPU wind uniforms, and building settings.
pub mod wind;

use bevy::prelude::*;

/// Convenience plugin group bundling all Phase 1 rendering and area-loading plugins.
pub struct AcruxPhase1Plugin;

impl Plugin for AcruxPhase1Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            gltf_avatar::GltfAvatarPlugin,
            terrain_render::TerrainRenderPlugin,
            procedural_models::ProceduralModelPlugin,
            actor_material::ActorMaterialPlugin,
            actor_animator::ActorAnimatorPlugin,
            area_loader::AreaLoaderPlugin,
        ));
    }
}

/// Plugin group for Phase 2 party play. Add after [`AcruxPhase1Plugin`].
pub struct AcruxPhase2Plugin;

impl Plugin for AcruxPhase2Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            party::PartyPlugin,
            light_buff::plugin,
            camera::DualCameraPlugin,
            input::GameInputPlugin,
            hud::HudPlugin,
            audio::AudioPlugin,
        ));
    }
}

/// Plugin group for Phase 3 navigation. Add after [`AcruxPhase2Plugin`], with
/// `AssetPlugin` and `PhysicsPlugins` already present.
pub struct AcruxPhase3Plugin;

impl Plugin for AcruxPhase3Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            acrux_nav::NavigationPlugin::default(),
            navigation::ClientNavigationPlugin,
        ));
    }
}

/// Plugin group for Phase 4 tactical combat. Add after [`AcruxPhase3Plugin`].
pub struct AcruxPhase4Plugin;

impl Plugin for AcruxPhase4Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(combat::CombatPlugin);
    }
}

/// Plugin group for Phase 7 stronghold presentation. Add after
/// [`AcruxPhase2Plugin`].
pub struct AcruxPhase7Plugin;

impl Plugin for AcruxPhase7Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(stronghold::StrongholdVisualsPlugin);
    }
}

/// Plugin group for Phase 6 dialogue state and banter timing without any
/// drawing. Add after [`AcruxPhase4Plugin`]; applications with a window add
/// [`dialogue::DialoguePlugin`] and [`banter::BanterPlugin`] after the
/// screens plugin instead, which include this logic.
pub struct AcruxPhase6Plugin;

impl Plugin for AcruxPhase6Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((dialogue::DialogueLogicPlugin, banter::BanterLogicPlugin));
    }
}
