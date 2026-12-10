// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Engine-independent navigation queries over baked tiles.

use crate::config::{
    NavConfig, SAMPLE_ABOVE_M, SAMPLE_BELOW_M, SAMPLE_HORIZONTAL_M, SAMPLE_VERTICAL_PREFERENCE,
    TileCoord,
};
use crate::mesh::{TileMesh, stitch};
use acrux_domain::types::WorldPos;
use landmass::{
    Archipelago, ArchipelagoOptions, CoordinateSystem, FromAgentRadius, HeightNavigationMesh,
    HeightPolygon, Island, IslandId, NavigationMesh, PathStep, PermittedAnimationLinks,
    PointSampleDistance3d, Transform, Vec3,
};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// `+Y`-up coordinates, matching `bevy_landmass`'s 3D system.
struct YUp;

impl CoordinateSystem for YUp {
    type Coordinate = Vec3;
    type SampleDistance = PointSampleDistance3d;

    const FLIP_POLYGONS: bool = true;

    fn to_landmass(v: &Vec3) -> Vec3 {
        Vec3::new(v.x, -v.z, v.y)
    }

    fn from_landmass(v: &Vec3) -> Vec3 {
        Vec3::new(v.x, v.z, -v.y)
    }
}

fn sample_distance() -> PointSampleDistance3d {
    PointSampleDistance3d {
        horizontal_distance: SAMPLE_HORIZONTAL_M,
        distance_above: SAMPLE_ABOVE_M,
        distance_below: SAMPLE_BELOW_M,
        vertical_preference_ratio: SAMPLE_VERTICAL_PREFERENCE,
        animation_link_max_vertical_distance: SAMPLE_ABOVE_M,
    }
}

/// Converts a tile mesh for any `landmass` coordinate system whose points are
/// built from `[x, y, z]` with `+Y` up.
pub(crate) fn to_landmass_mesh<CS: CoordinateSystem>(
    mesh: &TileMesh,
    point: impl Fn([f32; 3]) -> CS::Coordinate,
) -> NavigationMesh<CS> {
    NavigationMesh {
        vertices: mesh.vertices.iter().map(|&v| point(v)).collect(),
        polygons: mesh.polygons.clone(),
        polygon_type_indices: vec![0; mesh.polygons.len()],
        height_mesh: mesh.height_mesh.as_ref().map(|h| HeightNavigationMesh {
            polygons: h
                .patches
                .iter()
                .map(|p| HeightPolygon {
                    base_vertex_index: p.base_vertex,
                    vertex_count: p.vertex_count,
                    base_triangle_index: p.base_triangle,
                    triangle_count: p.triangle_count,
                })
                .collect(),
            vertices: h.vertices.iter().map(|&v| point(v)).collect(),
            triangles: h.triangles.clone(),
        }),
    }
}

/// A set of baked tiles that answers point and path queries.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_nav::{NavConfig, NavWorld, TileCoord};
///
/// let mut world = NavWorld::new(NavConfig::default());
/// assert!(!world.covers(WorldPos::ZERO));
/// // A baked tile with nothing walkable still counts as covered.
/// world.insert_tile(TileCoord { x: 0, z: 0 }, None);
/// assert!(world.covers(WorldPos::ZERO));
/// assert!(world.project(WorldPos::ZERO).is_none());
/// ```
pub struct NavWorld {
    config: NavConfig,
    baked: BTreeSet<TileCoord>,
    raw: BTreeMap<TileCoord, TileMesh>,
    islands: BTreeMap<TileCoord, IslandId>,
    archipelago: Archipelago<YUp>,
}

impl std::fmt::Debug for NavWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavWorld")
            .field("config", &self.config)
            .field("tiles", &self.baked)
            .finish_non_exhaustive()
    }
}

impl NavWorld {
    /// An empty world.
    ///
    /// # Examples
    ///
    /// ```
    /// let world = acrux_nav::NavWorld::new(acrux_nav::NavConfig::default());
    /// assert_eq!(world.tile_count(), 0);
    /// ```
    #[must_use]
    pub fn new(config: NavConfig) -> Self {
        Self {
            config,
            baked: BTreeSet::new(),
            raw: BTreeMap::new(),
            islands: BTreeMap::new(),
            archipelago: Archipelago::new(ArchipelagoOptions::from_agent_radius(
                config.agent_radius,
            )),
        }
    }

    /// Inserts or replaces a baked tile; `None` records a tile with nothing
    /// walkable. Neighboring seams are re-stitched.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::{NavConfig, NavWorld, TileCoord};
    ///
    /// let mut world = NavWorld::new(NavConfig::default());
    /// world.insert_tile(TileCoord { x: 2, z: 3 }, None);
    /// assert_eq!(world.tile_count(), 1);
    /// ```
    pub fn insert_tile(&mut self, coord: TileCoord, mesh: Option<TileMesh>) {
        self.baked.insert(coord);
        match mesh {
            Some(mesh) => self.raw.insert(coord, mesh),
            None => self.raw.remove(&coord),
        };
        self.refresh(coord);
    }

    /// Forgets a tile entirely.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::{NavConfig, NavWorld, TileCoord};
    ///
    /// let mut world = NavWorld::new(NavConfig::default());
    /// world.insert_tile(TileCoord { x: 0, z: 0 }, None);
    /// world.remove_tile(TileCoord { x: 0, z: 0 });
    /// assert_eq!(world.tile_count(), 0);
    /// ```
    pub fn remove_tile(&mut self, coord: TileCoord) {
        self.baked.remove(&coord);
        self.raw.remove(&coord);
        self.refresh(coord);
    }

    fn refresh(&mut self, changed: TileCoord) {
        for coord in changed.neighborhood() {
            let valid = stitch(&self.config, coord, &self.raw).and_then(|mesh| {
                to_landmass_mesh::<YUp>(&mesh, Vec3::from)
                    .validate()
                    .map_err(|err| tracing::warn!("invalid nav tile {coord:?}: {err}"))
                    .ok()
            });
            let Some(valid) = valid else {
                if let Some(id) = self.islands.remove(&coord) {
                    self.archipelago.remove_island(id);
                }
                continue;
            };
            let mesh = Arc::new(valid);
            match self.islands.get(&coord) {
                Some(&id) => {
                    if let Some(mut island) = self.archipelago.get_island_mut(id) {
                        island.set_nav_mesh(mesh);
                    }
                }
                None => {
                    let id = self.archipelago.add_island(Island::new(
                        Transform {
                            translation: Vec3::ZERO,
                            rotation: 0.0,
                        },
                        mesh,
                    ));
                    self.islands.insert(coord, id);
                }
            }
        }
        // Rebuilds island links; there are no agents to advance.
        self.archipelago.update(0.0);
    }

    /// Every walkable polygon of the baked tiles as world-space corners, for
    /// debug and editor overlays.
    ///
    /// # Examples
    ///
    /// ```
    /// let world = acrux_nav::NavWorld::new(acrux_nav::NavConfig::default());
    /// assert_eq!(world.polygons().count(), 0);
    /// ```
    pub fn polygons(&self) -> impl Iterator<Item = Vec<[f32; 3]>> + '_ {
        self.raw.values().flat_map(|mesh| {
            mesh.polygons
                .iter()
                .map(|polygon| polygon.iter().map(|&i| mesh.vertices[i]).collect())
        })
    }

    /// Number of baked tiles, including ones with nothing walkable.
    ///
    /// # Examples
    ///
    /// ```
    /// let world = acrux_nav::NavWorld::new(acrux_nav::NavConfig::default());
    /// assert_eq!(world.tile_count(), 0);
    /// ```
    #[must_use]
    pub fn tile_count(&self) -> usize {
        self.baked.len()
    }

    /// Whether the tile under `point` has been baked.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::WorldPos;
    /// let world = acrux_nav::NavWorld::new(acrux_nav::NavConfig::default());
    /// assert!(!world.covers(WorldPos::ZERO));
    /// ```
    #[must_use]
    pub fn covers(&self, point: WorldPos) -> bool {
        self.baked
            .contains(&self.config.tile_of(point.x(), point.z()))
    }

    /// Nearest walkable point within the sample distances of `point`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::WorldPos;
    /// let world = acrux_nav::NavWorld::new(acrux_nav::NavConfig::default());
    /// assert_eq!(world.project(WorldPos::ZERO), None);
    /// ```
    #[must_use]
    pub fn project(&self, point: WorldPos) -> Option<WorldPos> {
        self.archipelago
            .sample_point(Vec3::from(point.to_array()), &sample_distance())
            .ok()
            .map(|sample| WorldPos(sample.point().to_array()))
    }

    /// Waypoints from `from` to `to`: the start is excluded and the last entry
    /// is the walkable point nearest `to`. `None` when no route exists.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::WorldPos;
    /// let world = acrux_nav::NavWorld::new(acrux_nav::NavConfig::default());
    /// assert_eq!(world.find_path(WorldPos::ZERO, WorldPos::ZERO), None);
    /// ```
    #[must_use]
    pub fn find_path(&self, from: WorldPos, to: WorldPos) -> Option<Vec<WorldPos>> {
        let distance = sample_distance();
        let start = self
            .archipelago
            .sample_point(Vec3::from(from.to_array()), &distance)
            .ok()?;
        let end = self
            .archipelago
            .sample_point(Vec3::from(to.to_array()), &distance)
            .ok()?;
        let steps = self
            .archipelago
            .find_path(&start, &end, &HashMap::new(), PermittedAnimationLinks::All)
            .ok()?;
        Some(
            steps
                .into_iter()
                .skip(1)
                .filter_map(|step| match step {
                    PathStep::Waypoint(p) => Some(WorldPos(p.to_array())),
                    // No animation links are ever added.
                    PathStep::AnimationLink { .. } => None,
                })
                .collect(),
        )
    }
}
