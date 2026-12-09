// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! 3D navigation mesh and crowd steering subsystem.
//!
//! The core is engine-independent: tiled Recast baking ([`bake()`]), queries
//! ([`NavWorld`]), formations ([`formation`]), and animation blending
//! ([`locomotion_blend`]).
//!
//! With the default `engine` feature, `NavigationPlugin` bakes tiles from
//! `avian3d` static colliders and steers agents with `bevy_landmass`.

mod bake;
mod config;
pub mod formation;
mod locomotion;
mod mesh;
#[cfg(feature = "engine")]
mod navmesh;
#[cfg(feature = "engine")]
mod steering;
mod world;

pub use bake::{NavGeometry, bake, bake_tile};
pub use config::{
    CELL_HEIGHT_M, NavConfig, SAMPLE_ABOVE_M, SAMPLE_BELOW_M, SAMPLE_HORIZONTAL_M,
    SAMPLE_VERTICAL_PREFERENCE, TileCoord,
};
pub use locomotion::{
    Gait, IDLE_SPEED_THRESHOLD_MPS, LocomotionBlend, MAX_PLAYBACK_RATE, MIN_PLAYBACK_RATE,
    locomotion_blend,
};
pub use mesh::TileMesh;
pub use world::NavWorld;

#[cfg(feature = "engine")]
pub use navmesh::{
    ExcludeColliderFromNavmesh, NavArchipelago, NavMeshPlugin, NavMeshSystems, NavTiles,
};
#[cfg(feature = "engine")]
pub use steering::{
    CrowdAgent, CrowdSteering, CrowdVelocities, NavQueries, NavSteeringPlugin, NavigationPlugin,
};

use thiserror::Error;

/// Errors returned by the navigation subsystem.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum NavError {
    /// A [`NavConfig`] field is out of range.
    #[error("Invalid navigation config field '{0}'")]
    InvalidConfig(String),
    /// Recast could not build a tile.
    #[error("Navigation mesh bake failed: {0}")]
    Bake(String),
}
