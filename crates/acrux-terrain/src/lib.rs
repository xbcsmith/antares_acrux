// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural outdoor terrain, authorial stamps, biome scatter, and 3D WFC dungeons.
//!
//! This crate implements deterministic, headless procedural environment generation
//! from `acrux_domain::areas` specifications:
//! - [`stamps`]: non-destructive flattening pads, Catmull-Rom road splines, water planes,
//!   and scatter exclusion masks.
//! - [`heightmap`]: seeded multi-octave FBM terrain sampling (`noiz` + `noise`), 4-channel
//!   biome splat weights, skirted multi-LOD chunk meshes, and chunk caching.
//! - [`procgen`]: deterministic procedural 3D mesh builders and object generators.
//! - [`scatter`]: deterministic Bridson Poisson-disc prop scatter per chunk.
//! - [`wfc_dungeon`]: 3D Wave Function Collapse architectural kit layout generation
//!   with pinned room support via `bevy_procedural_tilemaps`.

mod chunk_mesh;
/// Deterministic outdoor heightmap sampling, splat weighting, LOD meshes, and chunk caching.
pub mod heightmap;
/// Deterministic procedural 3D mesh builders and generators.
pub mod procgen;
/// Deterministic Poisson-disc biome scatter generation per terrain chunk.
pub mod scatter;
/// Non-destructive authorial terrain stamps (flatten pads, roads, water levels).
pub mod stamps;
/// Deterministic 3D Wave Function Collapse dungeon layout generation.
pub mod wfc_dungeon;

pub use heightmap::{
    ChunkCache, ChunkCoord, ChunkMeshData, LodLevel, TerrainError, TerrainSample, TerrainSampler,
};
pub use procgen::{
    BoneNodeSpec, BonePoseDelta, GeneratedActorRig, HumanoidTemplateData, HumanoidTemplateError,
    LoftStation, MeshBuilder, ProcLod, ProcObjectMesh, ProcSubMesh, build_actor_rig,
    build_actor_rig_with_template, build_skinned_gear_mesh, build_static_ahmt_mesh,
    evaluate_actor_pose, flatten_actor_rig, generate_procedural_object, load_builtin_template,
    parse_humanoid_template, pose_actor_rig,
};
pub use scatter::{ScatterInstance, generate_chunk_scatter};
pub use stamps::{
    BuildingSiteFootprint, apply_stamps, is_excluded_from_scatter, road_mask,
    site_excludes_scatter, site_grass_scale_multiplier, site_pad_mask, smoothstep,
    water_elevation_at,
};
pub use wfc_dungeon::{WfcDungeonLayout, WfcError, WfcPlacedPiece, generate_wfc_dungeon};
