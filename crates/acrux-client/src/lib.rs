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

/// Campaign area loading for outdoor heightmap and WFC `.glb` dungeon zones.
pub mod area_loader;
/// GLTF 2.0 scene caching, normalization nodes, skeletal animations, and equipment sockets.
pub mod gltf_avatar;
/// GPU-instanced wind-swaying grass pipeline and blade mesh builder.
pub mod grass;
/// Day/night sky gradient, sun lighting, and procedural celestial meshes.
pub mod sky;
/// WGSL triplanar PBR terrain splatmap material extension.
pub mod terrain_material;
/// Chunked procedural terrain streaming, `avian3d` colliders, and biome scatter spawning.
pub mod terrain_render;

use bevy::prelude::*;

/// Convenience plugin group bundling all Phase 1 rendering and area-loading plugins.
pub struct AcruxPhase1Plugin;

impl Plugin for AcruxPhase1Plugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            gltf_avatar::GltfAvatarPlugin,
            terrain_render::TerrainRenderPlugin,
            area_loader::AreaLoaderPlugin,
        ));
    }
}
