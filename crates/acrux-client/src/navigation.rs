// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Connects the client to `acrux-nav`: the [`NavSource`] behind the movement
//! world, and tile resets when the area changes.

use crate::area_loader::{ActiveCampaign, sync_active_area};
use crate::movement_world::{ClientMovementWorld, NavSource};
use crate::session::AcruxSet;
use crate::terrain_render::ActiveTerrainState;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_nav::{CrowdVelocities, NavQueries, NavTiles};
use acrux_terrain::TerrainSampler;
use avian3d::prelude::SpatialQuery;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use std::sync::Arc;

/// [`NavSource`] over the baked tiles and the crowd simulation.
pub struct LiveNavigation<'a, 'w, 's> {
    /// Queries against the baked mesh.
    pub queries: &'a NavQueries<'w, 's>,
    /// Steering output of the previous frame.
    pub velocities: Option<&'a CrowdVelocities>,
}

impl NavSource for LiveNavigation<'_, '_, '_> {
    fn has_settled(&self) -> bool {
        self.queries.has_settled()
    }

    fn covers(&self, point: WorldPos) -> bool {
        self.queries.covers(point)
    }

    fn project(&self, point: WorldPos) -> Option<WorldPos> {
        self.queries.project(point)
    }

    fn find_path(&self, from: WorldPos, to: WorldPos) -> Option<Vec<WorldPos>> {
        self.queries.find_path(from, to)
    }

    fn steering(&self, uid: EntityUid) -> Option<[f32; 3]> {
        self.velocities?.velocity(uid).map(|v| v.to_array())
    }
}

/// Everything the simulation needs to ask about the physical world.
#[derive(SystemParam)]
pub struct HostWorld<'w, 's> {
    terrain: Option<Res<'w, ActiveTerrainState>>,
    spatial: Option<SpatialQuery<'w, 's>>,
    queries: Option<NavQueries<'w, 's>>,
    velocities: Option<Res<'w, CrowdVelocities>>,
}

impl HostWorld<'_, '_> {
    /// The outdoor height source, if the area has one.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(host: acrux_client::navigation::HostWorld) {
    /// let outdoors = host.sampler().is_some();
    /// # }
    /// ```
    #[must_use]
    pub fn sampler(&self) -> Option<Arc<TerrainSampler>> {
        self.terrain.as_ref().and_then(|t| t.sampler.clone())
    }

    /// Whether physics queries are available.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # fn system(host: acrux_client::navigation::HostWorld) {
    /// let can_cast_rays = host.has_physics();
    /// # }
    /// ```
    #[must_use]
    pub fn has_physics(&self) -> bool {
        self.spatial.is_some()
    }

    /// Runs `use_world` with a movement world over the current physics and
    /// navigation state.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use acrux_client::navigation::HostWorld;
    /// use acrux_sim::MovementWorld;
    ///
    /// fn system(host: HostWorld) {
    ///     let ready = host.with_world(|world| world.navigation_ready());
    /// }
    /// ```
    pub fn with_world<R>(&self, use_world: impl FnOnce(&ClientMovementWorld) -> R) -> R {
        let sampler = self.sampler();
        let nav = self.queries.as_ref().map(|queries| LiveNavigation {
            queries,
            velocities: self.velocities.as_deref(),
        });
        use_world(&ClientMovementWorld {
            sampler: sampler.as_deref(),
            spatial: self.spatial.as_ref(),
            nav: nav.as_ref().map(|n| n as &dyn NavSource),
        })
    }
}

/// Discards the previous area's tiles as soon as another area is loaded.
fn reset_tiles_on_area_change(
    campaign: Option<Res<ActiveCampaign>>,
    tiles: Option<ResMut<NavTiles>>,
    mut last: Local<Option<ContentId>>,
) {
    let (Some(campaign), Some(mut tiles)) = (campaign, tiles) else {
        return;
    };
    if campaign.loaded_area_id == *last {
        return;
    }
    if last.is_some() {
        tiles.reset();
    }
    last.clone_from(&campaign.loaded_area_id);
}

/// Client-side navigation bookkeeping. Added by [`crate::AcruxPhase3Plugin`].
pub struct ClientNavigationPlugin;

impl Plugin for ClientNavigationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            reset_tiles_on_area_change
                .after(sync_active_area)
                .before(AcruxSet::Simulate),
        );
    }
}
