// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Tiled NavMesh baking from static `avian3d` colliders.
//!
//! Every frame, in [`PreUpdate`], the static colliders are compared with what
//! was last baked. Only the tiles touched by a collider that appeared,
//! disappeared, moved, changed shape, or gained or lost
//! [`ExcludeColliderFromNavmesh`] are baked again.

mod systems;

use crate::config::{
    NavConfig, SAMPLE_ABOVE_M, SAMPLE_BELOW_M, SAMPLE_VERTICAL_PREFERENCE, TileCoord,
};
use crate::mesh::TileMesh;
use acrux_domain::types::WorldPos;
use avian_rerecast::AvianBackendPlugin;
pub use avian_rerecast::ExcludeColliderFromNavmesh;
use avian3d::parry::shape::SharedShape;
use bevy::prelude::*;
use bevy_landmass::coords::ThreeD;
use bevy_landmass::{
    Archipelago3d, ArchipelagoOptions, FromAgentRadius, Landmass3dPlugin, LandmassSystems,
    PointSampleDistance3d,
};
use bevy_rerecast::{Navmesh, NavmeshPlugins};
use std::collections::{BTreeMap, BTreeSet};
use systems::{bake_tiles, track_colliders};

/// How far from the mesh, horizontally, an agent or its target still snaps on.
const AGENT_SAMPLE_HORIZONTAL_M: f32 = 0.6;
/// How far ahead agents avoid each other.
const AVOIDANCE_HORIZON_S: f32 = 1.0;

/// Bakes tiled NavMeshes from static colliders into one [`Archipelago3d`].
///
/// Add it after `AssetPlugin` and avian's `PhysicsPlugins`. It adds
/// `bevy_rerecast`, the avian backend, and `bevy_landmass` (running in
/// [`PreUpdate`]), so hosts must not add those themselves. An invalid config is
/// logged and replaced by the default.
///
/// A collider is baked when it belongs to a static [`RigidBody`] and is neither
/// a [`Sensor`], [`ColliderDisabled`], nor [`ExcludeColliderFromNavmesh`].
/// Open a door by inserting [`ExcludeColliderFromNavmesh`] on its collider
/// entity (or on its body, to exclude all of the body's colliders) and close it
/// by removing the component.
///
/// # Examples
///
/// ```no_run
/// use acrux_nav::{NavConfig, NavMeshPlugin};
/// use avian3d::prelude::PhysicsPlugins;
/// use bevy::prelude::*;
///
/// App::new()
///     .add_plugins((DefaultPlugins, PhysicsPlugins::default()))
///     .add_plugins(NavMeshPlugin { config: NavConfig::default() })
///     .run();
/// ```
///
/// [`RigidBody`]: avian3d::prelude::RigidBody
/// [`Sensor`]: avian3d::prelude::Sensor
/// [`ColliderDisabled`]: avian3d::prelude::ColliderDisabled
#[derive(Debug, Clone, Copy, Default)]
pub struct NavMeshPlugin {
    /// Agent dimensions and tile size.
    pub config: NavConfig,
}

/// The [`PreUpdate`] systems that detect collider changes and publish tiles.
/// They run before `bevy_landmass` updates.
///
/// # Examples
///
/// ```
/// use acrux_nav::NavMeshSystems;
/// use bevy::prelude::*;
///
/// fn before_baking() {}
/// App::new().add_systems(PreUpdate, before_baking.before(NavMeshSystems));
/// ```
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct NavMeshSystems;

/// The entity holding the [`Archipelago3d`] that tiles and agents share.
///
/// # Examples
///
/// ```
/// use acrux_nav::NavArchipelago;
/// use bevy::prelude::Entity;
///
/// let archipelago = NavArchipelago(Entity::PLACEHOLDER);
/// assert_eq!(archipelago.0, Entity::PLACEHOLDER);
/// ```
#[derive(Resource, Debug, Clone, Copy)]
pub struct NavArchipelago(pub Entity);

/// What was last seen of a baked collider.
struct Tracked {
    position: Vec3,
    rotation: Quat,
    shape: SharedShape,
    min: Vec3,
    max: Vec3,
    tiles: Vec<TileCoord>,
}

/// State of every navigation tile.
///
/// Values are as of the most recent [`PreUpdate`]. A tile is "baked" once
/// Recast has finished it, even if nothing in it is walkable. Colliders still
/// being constructed by `ColliderConstructor` are unknown until they exist.
///
/// # Examples
///
/// ```no_run
/// use acrux_nav::NavTiles;
/// use bevy::prelude::*;
///
/// fn report(tiles: Res<NavTiles>) {
///     info!("{} tiles, ready: {}", tiles.tile_count(), tiles.is_ready());
/// }
/// ```
#[derive(Resource)]
pub struct NavTiles {
    config: NavConfig,
    colliders: BTreeMap<Entity, Tracked>,
    waiting: bool,
    dirty: BTreeSet<TileCoord>,
    pending: BTreeMap<TileCoord, Handle<Navmesh>>,
    baked: BTreeSet<TileCoord>,
    raw: BTreeMap<TileCoord, TileMesh>,
    islands: BTreeMap<TileCoord, (Entity, TileMesh)>,
    bakes: BTreeMap<TileCoord, u64>,
    settled: bool,
    reset_requested: bool,
}

impl NavTiles {
    fn new(config: NavConfig) -> Self {
        Self {
            config,
            colliders: BTreeMap::new(),
            waiting: false,
            dirty: BTreeSet::new(),
            pending: BTreeMap::new(),
            baked: BTreeSet::new(),
            raw: BTreeMap::new(),
            islands: BTreeMap::new(),
            bakes: BTreeMap::new(),
            settled: false,
            reset_requested: false,
        }
    }

    /// The configuration tiles are baked with.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(tiles: bevy::prelude::Res<acrux_nav::NavTiles>) {
    /// let edge = tiles.config().tile_size();
    /// # }
    /// ```
    #[must_use]
    pub fn config(&self) -> &NavConfig {
        &self.config
    }

    /// Whether at least one tile exists and no change is waiting to be baked.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(tiles: bevy::prelude::Res<acrux_nav::NavTiles>) {
    /// let up_to_date = tiles.is_ready();
    /// # }
    /// ```
    #[must_use]
    pub fn is_ready(&self) -> bool {
        !self.reset_requested
            && !self.waiting
            && self.dirty.is_empty()
            && self.pending.is_empty()
            && !self.baked.is_empty()
    }

    /// Whether [`NavTiles::is_ready`] has been true since startup or the last
    /// [`NavTiles::reset`]. Stays true while later changes re-bake, so use it
    /// to gate AI that should keep running as doors open or terrain streams.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(tiles: bevy::prelude::Res<acrux_nav::NavTiles>) {
    /// let may_start_ai = tiles.has_settled();
    /// # }
    /// ```
    #[must_use]
    pub fn has_settled(&self) -> bool {
        self.settled
    }

    /// Number of baked tiles.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(tiles: bevy::prelude::Res<acrux_nav::NavTiles>) {
    /// let count = tiles.tile_count();
    /// # }
    /// ```
    #[must_use]
    pub fn tile_count(&self) -> usize {
        self.baked.len()
    }

    /// Total tile bakes finished since startup or the last reset.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(tiles: bevy::prelude::Res<acrux_nav::NavTiles>) {
    /// let work_done = tiles.bake_count();
    /// # }
    /// ```
    #[must_use]
    pub fn bake_count(&self) -> u64 {
        self.bakes.values().sum()
    }

    /// Times one tile has been baked since startup or the last reset.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(tiles: bevy::prelude::Res<acrux_nav::NavTiles>) {
    /// let times = tiles.tile_bake_count(acrux_nav::TileCoord { x: 0, z: 0 });
    /// # }
    /// ```
    #[must_use]
    pub fn tile_bake_count(&self, coord: TileCoord) -> u64 {
        self.bakes.get(&coord).copied().unwrap_or(0)
    }

    /// Whether the tile under `point` has been baked.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(tiles: bevy::prelude::Res<acrux_nav::NavTiles>) {
    /// let known = tiles.covers(acrux_domain::types::WorldPos::ZERO);
    /// # }
    /// ```
    #[must_use]
    pub fn covers(&self, point: WorldPos) -> bool {
        self.baked
            .contains(&self.config.tile_of(point.x(), point.z()))
    }

    /// Discards every tile and bakes the current colliders from scratch, for
    /// example when the host switches areas.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(mut tiles: bevy::prelude::ResMut<acrux_nav::NavTiles>) {
    /// tiles.reset();
    /// # }
    /// ```
    pub fn reset(&mut self) {
        self.reset_requested = true;
        self.settled = false;
    }
}

impl Plugin for NavMeshPlugin {
    fn build(&self, app: &mut App) {
        let config = match self.config.validate() {
            Ok(()) => self.config,
            Err(err) => {
                error!("{err}; using the default navigation config");
                NavConfig::default()
            }
        };
        app.add_plugins((
            NavmeshPlugins::default(),
            AvianBackendPlugin::default(),
            Landmass3dPlugin::default().in_schedule(PreUpdate),
        ));

        let mut options = ArchipelagoOptions::<ThreeD>::from_agent_radius(config.agent_radius);
        options.point_sample_distance = PointSampleDistance3d {
            horizontal_distance: AGENT_SAMPLE_HORIZONTAL_M,
            distance_above: SAMPLE_ABOVE_M,
            distance_below: SAMPLE_BELOW_M,
            vertical_preference_ratio: SAMPLE_VERTICAL_PREFERENCE,
            animation_link_max_vertical_distance: SAMPLE_ABOVE_M,
        };
        options.avoidance_time_horizon = AVOIDANCE_HORIZON_S;
        let archipelago = app.world_mut().spawn(Archipelago3d::new(options)).id();

        app.insert_resource(NavArchipelago(archipelago))
            .insert_resource(NavTiles::new(config))
            .configure_sets(
                PreUpdate,
                NavMeshSystems.before(LandmassSystems::SyncExistence),
            )
            .add_systems(
                PreUpdate,
                (track_colliders, bake_tiles).chain().in_set(NavMeshSystems),
            );
    }
}
