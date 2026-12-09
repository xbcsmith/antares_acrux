// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Engine-independent tiled NavMesh baking from a triangle soup.
//!
//! Runs the same Recast pipeline as `bevy_rerecast`, so headless validation
//! agrees with what the game bakes from its colliders.

use crate::NavError;
use crate::config::{CELL_HEIGHT_M, NavConfig, TileCoord};
use crate::mesh::{HeightMesh, HeightPatch, TileMesh};
use crate::world::NavWorld;
use acrux_domain::types::WorldPos;
use glam::{UVec3, Vec3, Vec3A};
use rerecast::{
    Aabb3d, AreaType, BuildContoursFlags, ConfigBuilder, DetailNavmesh, HeightfieldBuilder,
    PolygonNavmesh, TriMesh,
};
use std::collections::BTreeSet;

/// Sides used to approximate cylinders.
const CYLINDER_SIDES: u32 = 12;

/// Static world geometry to bake. Triangles wind counter-clockwise seen from
/// their outer side, so walkable surfaces face `+Y`.
///
/// # Examples
///
/// ```
/// use acrux_domain::types::WorldPos;
/// use acrux_nav::{NavConfig, NavGeometry, bake};
///
/// let mut floor = NavGeometry::default();
/// floor.add_cuboid(WorldPos::from_xyz(8.0, -0.25, 8.0), [8.0, 0.25, 8.0], 0.0);
/// let world = bake(&floor, NavConfig::default()).expect("bakes");
/// let path = world.find_path(
///     WorldPos::from_xyz(2.0, 0.0, 2.0),
///     WorldPos::from_xyz(12.0, 0.0, 12.0),
/// );
/// assert!(path.is_some());
/// ```
#[derive(Debug, Clone, Default)]
pub struct NavGeometry {
    vertices: Vec<Vec3A>,
    triangles: Vec<UVec3>,
}

impl NavGeometry {
    /// Appends an indexed triangle mesh. Triangles with bad indices are skipped.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut geometry = acrux_nav::NavGeometry::default();
    /// geometry.add_mesh(
    ///     &[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
    ///     &[[0, 1, 2], [0, 1, 9]],
    /// );
    /// assert_eq!(geometry.triangle_count(), 1);
    /// ```
    pub fn add_mesh(&mut self, vertices: &[[f32; 3]], triangles: &[[u32; 3]]) {
        let base = self.vertices.len() as u32;
        self.vertices
            .extend(vertices.iter().map(|&v| Vec3A::from(v)));
        self.triangles.extend(
            triangles
                .iter()
                .filter(|t| t.iter().all(|&i| (i as usize) < vertices.len()))
                .map(|&t| UVec3::from(t) + UVec3::splat(base)),
        );
    }

    /// Appends a solid box centered on `center`, rotated `yaw_rad` about `+Y`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::WorldPos;
    ///
    /// let mut geometry = acrux_nav::NavGeometry::default();
    /// geometry.add_cuboid(WorldPos::ZERO, [1.0, 1.0, 1.0], 0.0);
    /// assert_eq!(geometry.triangle_count(), 12);
    /// ```
    pub fn add_cuboid(&mut self, center: WorldPos, half_extents: [f32; 3], yaw_rad: f32) {
        let [hx, hy, hz] = half_extents;
        let (sin, cos) = yaw_rad.sin_cos();
        let corners: Vec<[f32; 3]> = (0..8)
            .map(|i| {
                let x = if i & 1 == 0 { -hx } else { hx };
                let y = if i & 2 == 0 { -hy } else { hy };
                let z = if i & 4 == 0 { -hz } else { hz };
                [
                    center.x() + x * cos + z * sin,
                    center.y() + y,
                    center.z() - x * sin + z * cos,
                ]
            })
            .collect();
        // Two outward-facing triangles per face.
        self.add_mesh(
            &corners,
            &[
                [2, 6, 7],
                [2, 7, 3],
                [0, 1, 5],
                [0, 5, 4],
                [4, 5, 7],
                [4, 7, 6],
                [0, 2, 3],
                [0, 3, 1],
                [1, 3, 7],
                [1, 7, 5],
                [0, 4, 6],
                [0, 6, 2],
            ],
        );
    }

    /// Appends a solid upright cylinder standing on `base`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::types::WorldPos;
    ///
    /// let mut geometry = acrux_nav::NavGeometry::default();
    /// geometry.add_cylinder(WorldPos::ZERO, 0.5, 4.0);
    /// assert!(geometry.triangle_count() > 0);
    /// ```
    pub fn add_cylinder(&mut self, base: WorldPos, radius: f32, height: f32) {
        let ring = |y: f32| {
            (0..CYLINDER_SIDES).map(move |i| {
                let angle = i as f32 / CYLINDER_SIDES as f32 * std::f32::consts::TAU;
                [
                    base.x() + radius * angle.sin(),
                    y,
                    base.z() + radius * angle.cos(),
                ]
            })
        };
        let mut vertices: Vec<[f32; 3]> = ring(base.y()).chain(ring(base.y() + height)).collect();
        let bottom = vertices.len() as u32;
        vertices.push([base.x(), base.y(), base.z()]);
        let top = bottom + 1;
        vertices.push([base.x(), base.y() + height, base.z()]);
        let n = CYLINDER_SIDES;
        let triangles: Vec<[u32; 3]> = (0..n)
            .flat_map(|i| {
                let j = (i + 1) % n;
                [
                    [i, j, j + n],
                    [i, j + n, i + n],
                    [top, i + n, j + n],
                    [bottom, j, i],
                ]
            })
            .collect();
        self.add_mesh(&vertices, &triangles);
    }

    /// Appends a walkable height field over `[min_x, min_z, max_x, max_z]`,
    /// sampled about every `step` meters.
    ///
    /// # Examples
    ///
    /// ```
    /// let mut geometry = acrux_nav::NavGeometry::default();
    /// geometry.add_heightfield([0.0, 0.0, 4.0, 4.0], 1.0, |x, _| x * 0.1);
    /// assert_eq!(geometry.triangle_count(), 32);
    /// ```
    pub fn add_heightfield(&mut self, area: [f32; 4], step: f32, height: impl Fn(f32, f32) -> f32) {
        let [min_x, min_z, max_x, max_z] = area;
        let cells = |span: f32| (span / step.max(0.05)).ceil().max(1.0) as u32;
        let (nx, nz) = (cells(max_x - min_x), cells(max_z - min_z));
        let vertices: Vec<[f32; 3]> = (0..=nz)
            .flat_map(|j| (0..=nx).map(move |i| (i, j)))
            .map(|(i, j)| {
                let x = min_x + (max_x - min_x) * i as f32 / nx as f32;
                let z = min_z + (max_z - min_z) * j as f32 / nz as f32;
                [x, height(x, z), z]
            })
            .collect();
        let row = nx + 1;
        let triangles: Vec<[u32; 3]> = (0..nz)
            .flat_map(|j| (0..nx).map(move |i| j * row + i))
            .flat_map(|a| [[a, a + row, a + 1], [a + 1, a + row, a + row + 1]])
            .collect();
        self.add_mesh(&vertices, &triangles);
    }

    /// Number of triangles added so far.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(acrux_nav::NavGeometry::default().triangle_count(), 0);
    /// ```
    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.triangles.len()
    }

    fn corners(&self, triangle: UVec3) -> [Vec3A; 3] {
        triangle.to_array().map(|i| self.vertices[i as usize])
    }

    /// Tiles whose bake volume any triangle touches.
    fn tiles(&self, config: &NavConfig) -> BTreeSet<TileCoord> {
        self.triangles
            .iter()
            .flat_map(|&t| {
                let [a, b, c] = self.corners(t);
                let (min, max) = (a.min(b).min(c), a.max(b).max(c));
                config.tiles_touching([min.x, min.z], [max.x, max.z])
            })
            .collect()
    }

    /// The triangles overlapping a horizontal box, with their vertical range.
    fn clip(&self, min: [f32; 3], max: [f32; 3]) -> Option<(TriMesh, f32, f32)> {
        let mut mesh = TriMesh::default();
        let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
        for &triangle in &self.triangles {
            let corners = self.corners(triangle);
            let [a, b, c] = corners;
            let (tmin, tmax) = (a.min(b).min(c), a.max(b).max(c));
            if tmax.x < min[0] || tmin.x > max[0] || tmax.z < min[2] || tmin.z > max[2] {
                continue;
            }
            let base = mesh.vertices.len() as u32;
            mesh.vertices.extend(corners);
            mesh.indices.push(UVec3::new(base, base + 1, base + 2));
            mesh.area_types.push(AreaType::NOT_WALKABLE);
            low = low.min(tmin.y);
            high = high.max(tmax.y);
        }
        (!mesh.indices.is_empty()).then_some((mesh, low, high))
    }
}

fn to_tile_mesh(polygon: &PolygonNavmesh, detail: &DetailNavmesh) -> TileMesh {
    let origin = polygon.aabb.min;
    let scale = Vec3::new(polygon.cell_size, polygon.cell_height, polygon.cell_size);
    let per_polygon = polygon.max_vertices_per_polygon as usize;
    TileMesh {
        vertices: polygon
            .vertices
            .iter()
            .map(|v| (origin + v.as_vec3() * scale).to_array())
            .collect(),
        // Winding matches `landmass_rerecast`.
        polygons: (0..polygon.polygon_count())
            .map(|i| {
                polygon.polygons[i * per_polygon..][..per_polygon]
                    .iter()
                    .rev()
                    .filter(|index| **index != PolygonNavmesh::NO_INDEX)
                    .map(|index| *index as usize)
                    .collect()
            })
            .collect(),
        height_mesh: Some(HeightMesh {
            patches: detail
                .meshes
                .iter()
                .map(|m| HeightPatch {
                    base_vertex: m.base_vertex_index,
                    vertex_count: m.vertex_count,
                    base_triangle: m.base_triangle_index,
                    triangle_count: m.triangle_count,
                })
                .collect(),
            vertices: detail.vertices.iter().map(|v| v.to_array()).collect(),
            triangles: detail
                .triangles
                .iter()
                .map(|&[a, b, c]| [a, c, b])
                .collect(),
        }),
    }
}

fn bake_error(error: impl std::fmt::Display) -> NavError {
    NavError::Bake(error.to_string())
}

/// Bakes one tile. Returns `None` when the tile has nothing walkable.
///
/// # Errors
///
/// Returns [`NavError`] when the configuration is invalid or Recast fails.
///
/// # Examples
///
/// ```
/// use acrux_nav::{NavConfig, NavGeometry, TileCoord, bake_tile};
///
/// let empty = bake_tile(&NavGeometry::default(), &NavConfig::default(), TileCoord { x: 0, z: 0 });
/// assert_eq!(empty, Ok(None));
/// ```
pub fn bake_tile(
    geometry: &NavGeometry,
    config: &NavConfig,
    coord: TileCoord,
) -> Result<Option<TileMesh>, NavError> {
    config.validate()?;
    // Heights are unknown until the triangles are clipped.
    let (min, max) = config.bake_bounds(coord, 0.0, 0.0);
    let Some((mut trimesh, low, high)) = geometry.clip(min, max) else {
        return Ok(None);
    };
    let (min, max) = config.bake_bounds(coord, low, high);
    let recast = ConfigBuilder {
        agent_radius: config.agent_radius,
        agent_height: config.agent_height,
        walkable_climb: config.recast_climb(),
        walkable_slope_angle: config.max_slope_deg.to_radians(),
        cell_size_fraction: config.agent_radius / config.cell_size(),
        cell_height_fraction: config.agent_radius / CELL_HEIGHT_M,
        tile_size: config.tile_cells(),
        tiling: true,
        aabb: Aabb3d {
            min: Vec3::from(min),
            max: Vec3::from(max),
        },
        contour_flags: BuildContoursFlags::default(),
        ..ConfigBuilder::default()
    }
    .build();

    trimesh.mark_walkable_triangles(recast.walkable_slope_angle);
    let mut heightfield = HeightfieldBuilder {
        aabb: recast.aabb,
        cell_size: recast.cell_size,
        cell_height: recast.cell_height,
    }
    .build()
    .map_err(bake_error)?;
    heightfield
        .rasterize_triangles(&trimesh, recast.walkable_climb)
        .map_err(bake_error)?;
    heightfield.filter_low_hanging_walkable_obstacles(recast.walkable_climb);
    heightfield.filter_ledge_spans(recast.walkable_height, recast.walkable_climb);
    heightfield.filter_walkable_low_height_spans(recast.walkable_height);
    let mut compact = heightfield
        .into_compact(recast.walkable_height, recast.walkable_climb)
        .map_err(bake_error)?;
    compact.erode_walkable_area(recast.walkable_radius);
    compact.build_distance_field();
    compact
        .build_regions(
            recast.border_size,
            recast.min_region_area,
            recast.merge_region_area,
        )
        .map_err(bake_error)?;
    let contours = compact.build_contours(
        recast.max_simplification_error,
        recast.max_edge_len,
        recast.contour_flags,
    );
    if contours.contours.is_empty() {
        return Ok(None);
    }
    let polygons = contours
        .into_polygon_mesh(recast.max_vertices_per_polygon)
        .map_err(bake_error)?;
    if polygons.polygon_count() == 0 {
        return Ok(None);
    }
    let detail = DetailNavmesh::new(
        &polygons,
        &compact,
        recast.detail_sample_dist,
        recast.detail_sample_max_error,
    )
    .map_err(bake_error)?;
    let mut mesh = to_tile_mesh(&polygons, &detail);
    mesh.snap_to_borders(config, coord);
    Ok(Some(mesh))
}

/// Bakes every tile the geometry touches into a queryable [`NavWorld`].
///
/// # Errors
///
/// Returns [`NavError`] when the configuration is invalid or Recast fails.
///
/// # Examples
///
/// ```
/// use acrux_nav::{NavConfig, NavGeometry, bake};
///
/// let world = bake(&NavGeometry::default(), NavConfig::default()).expect("bakes");
/// assert_eq!(world.tile_count(), 0);
/// ```
pub fn bake(geometry: &NavGeometry, config: NavConfig) -> Result<NavWorld, NavError> {
    config.validate()?;
    let mut world = NavWorld::new(config);
    for coord in geometry.tiles(&config) {
        let mesh = bake_tile(geometry, &config, coord)?;
        world.insert_tile(coord, mesh);
    }
    Ok(world)
}
