// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Engine-neutral tile meshes and seam stitching.
//!
//! `landmass` links two islands only where their boundary edges agree within
//! one centimeter, but Recast draws each tile-border edge as a straight line
//! between that tile's own region corners. [`stitch`] gives both sides of a
//! seam the same vertices and heights.

use crate::config::{NavConfig, TileCoord};
use std::collections::BTreeMap;

/// Distance within which a vertex counts as lying on a tile border.
const SNAP_M: f32 = 0.05;

/// Border points closer in height than this fraction of the agent height are on
/// the same floor: stacked floors are at least one agent height apart.
const SAME_FLOOR_FRACTION: f32 = 0.75;

/// Per-polygon slice of the detail (height) mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HeightPatch {
    pub base_vertex: u32,
    pub vertex_count: u32,
    pub base_triangle: u32,
    pub triangle_count: u32,
}

/// Detail mesh giving accurate heights inside polygons.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct HeightMesh {
    pub patches: Vec<HeightPatch>,
    pub vertices: Vec<[f32; 3]>,
    pub triangles: Vec<[u8; 3]>,
}

/// The navigation mesh of one baked tile, in world coordinates (`+Y` up).
///
/// Produced by [`crate::bake_tile`] and consumed by
/// [`crate::NavWorld::insert_tile`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TileMesh {
    pub(crate) vertices: Vec<[f32; 3]>,
    pub(crate) polygons: Vec<Vec<usize>>,
    pub(crate) height_mesh: Option<HeightMesh>,
}

impl TileMesh {
    /// Number of walkable polygons.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(acrux_nav::TileMesh::default().polygon_count(), 0);
    /// ```
    #[must_use]
    pub fn polygon_count(&self) -> usize {
        self.polygons.len()
    }

    /// Moves vertices that are nearly on a tile border exactly onto it.
    pub(crate) fn snap_to_borders(&mut self, config: &NavConfig, coord: TileCoord) {
        let [min_x, min_z, max_x, max_z] = config.tile_bounds(coord);
        for vertex in &mut self.vertices {
            for (axis, line) in [(0, min_x), (0, max_x), (2, min_z), (2, max_z)] {
                if (vertex[axis] - line).abs() <= SNAP_M {
                    vertex[axis] = line;
                }
            }
        }
    }
}

/// A tile border line: vertices with `vertex[axis] == value` lie on it.
#[derive(Clone, Copy)]
struct Line {
    axis: usize,
    value: f32,
}

impl Line {
    fn holds(self, v: [f32; 3]) -> bool {
        v[self.axis] == self.value
    }

    /// Coordinate running along the line.
    fn along(self, v: [f32; 3]) -> f32 {
        v[2 - self.axis]
    }
}

fn lines_of(config: &NavConfig, coord: TileCoord) -> [Line; 4] {
    let [min_x, min_z, max_x, max_z] = config.tile_bounds(coord);
    [(0, min_x), (0, max_x), (2, min_z), (2, max_z)].map(|(axis, value)| Line { axis, value })
}

fn edges(mesh: &TileMesh) -> impl Iterator<Item = ([f32; 3], [f32; 3])> + '_ {
    mesh.polygons.iter().flat_map(move |polygon| {
        (0..polygon.len()).map(move |i| {
            (
                mesh.vertices[polygon[i]],
                mesh.vertices[polygon[(i + 1) % polygon.len()]],
            )
        })
    })
}

/// Height of `mesh`'s border edge passing through `point`, nearest to `near_y`.
fn border_height(mesh: &TileMesh, line: Line, t: f32, near_y: f32) -> Option<f32> {
    edges(mesh)
        .filter(|(a, b)| line.holds(*a) && line.holds(*b))
        .filter_map(|(a, b)| {
            let (ta, tb) = (line.along(a), line.along(b));
            let span = tb - ta;
            if span.abs() < SNAP_M || t < ta.min(tb) - SNAP_M || t > ta.max(tb) + SNAP_M {
                return None;
            }
            let f = ((t - ta) / span).clamp(0.0, 1.0);
            Some(a[1] + (b[1] - a[1]) * f)
        })
        .min_by(|a, b| (a - near_y).abs().total_cmp(&(b - near_y).abs()))
}

/// Height every tile meeting at `vertex` agrees on: the mean of their raw
/// heights that lie on the same floor.
fn shared_height(
    config: &NavConfig,
    coord: TileCoord,
    raw: &BTreeMap<TileCoord, TileMesh>,
    vertex: [f32; 3],
) -> f32 {
    let lines: Vec<Line> = lines_of(config, coord)
        .into_iter()
        .filter(|line| line.holds(vertex))
        .collect();
    let (mut sum, mut count) = (0.0, 0_u32);
    for mesh in coord.neighborhood().filter_map(|c| raw.get(&c)) {
        let height = lines
            .iter()
            .filter_map(|&line| border_height(mesh, line, line.along(vertex), vertex[1]))
            .min_by(|a, b| (a - vertex[1]).abs().total_cmp(&(b - vertex[1]).abs()));
        if let Some(h) =
            height.filter(|h| (h - vertex[1]).abs() <= config.agent_height * SAME_FLOOR_FRACTION)
        {
            sum += h;
            count += 1;
        }
    }
    if count == 0 {
        vertex[1]
    } else {
        sum / count as f32
    }
}

/// Neighbors' vertices that fall inside the border edge `a`-`b`, ordered from
/// `a`, with this edge's own interpolated height.
fn seam_points(
    config: &NavConfig,
    coord: TileCoord,
    raw: &BTreeMap<TileCoord, TileMesh>,
    line: Line,
    a: [f32; 3],
    b: [f32; 3],
) -> Vec<[f32; 3]> {
    let (ta, tb) = (line.along(a), line.along(b));
    let (low, high) = (ta.min(tb) + SNAP_M, ta.max(tb) - SNAP_M);
    let mut points: Vec<(f32, [f32; 3])> = coord
        .neighborhood()
        .filter(|&c| c != coord)
        .filter_map(|c| raw.get(&c))
        .flat_map(|mesh| mesh.vertices.iter().copied())
        .filter(|&v| line.holds(v) && line.along(v) > low && line.along(v) < high)
        .filter_map(|v| {
            let f = (line.along(v) - ta) / (tb - ta);
            let mut point = v;
            point[1] = a[1] + (b[1] - a[1]) * f;
            ((point[1] - v[1]).abs() <= config.agent_height * SAME_FLOOR_FRACTION)
                .then_some((f, point))
        })
        .collect();
    points.sort_by(|a, b| a.0.total_cmp(&b.0));
    points.dedup_by(|a, b| (line.along(a.1) - line.along(b.1)).abs() < SNAP_M);
    points.into_iter().map(|(_, point)| point).collect()
}

/// The mesh of `coord` adjusted to meet its neighbors in `raw` exactly.
pub(crate) fn stitch(
    config: &NavConfig,
    coord: TileCoord,
    raw: &BTreeMap<TileCoord, TileMesh>,
) -> Option<TileMesh> {
    let source = raw.get(&coord)?;
    let mut out = source.clone();
    let lines = lines_of(config, coord);

    for polygon in &mut out.polygons {
        let mut refined = Vec::with_capacity(polygon.len());
        for i in 0..polygon.len() {
            let (start, end) = (polygon[i], polygon[(i + 1) % polygon.len()]);
            refined.push(start);
            let (a, b) = (source.vertices[start], source.vertices[end]);
            let Some(&line) = lines.iter().find(|l| l.holds(a) && l.holds(b)) else {
                continue;
            };
            for point in seam_points(config, coord, raw, line, a, b) {
                refined.push(out.vertices.len());
                out.vertices.push(point);
            }
        }
        *polygon = refined;
    }

    for vertex in &mut out.vertices {
        if lines.iter().any(|line| line.holds(*vertex)) {
            vertex[1] = shared_height(config, coord, raw, *vertex);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(x0: f32, x1: f32, y0: f32, y1: f32) -> TileMesh {
        TileMesh {
            vertices: vec![[x0, y0, 0.0], [x0, y1, 16.0], [x1, y1, 16.0], [x1, y0, 0.0]],
            polygons: vec![vec![0, 1, 2, 3]],
            height_mesh: None,
        }
    }

    #[test]
    fn test_stitch_gives_both_sides_of_a_seam_identical_vertices() {
        let config = NavConfig::default();
        let (west, east) = (TileCoord { x: 0, z: 0 }, TileCoord { x: 1, z: 0 });
        // The eastern tile has an extra seam vertex and sits slightly higher.
        let mut bent = quad(16.0, 32.0, 0.1, 0.3);
        bent.vertices.push([16.0, 0.4, 8.0]);
        bent.polygons = vec![vec![0, 4, 1, 2, 3]];
        let raw = BTreeMap::from([(west, quad(0.0, 16.0, 0.0, 0.2)), (east, bent)]);

        let seam = |coord| {
            let mut points: Vec<[f32; 3]> = stitch(&config, coord, &raw)
                .map(|m| m.vertices)
                .unwrap_or_default()
                .into_iter()
                .filter(|v| v[0] == 16.0)
                .collect();
            points.sort_by(|a, b| a[2].total_cmp(&b[2]));
            points
        };
        assert_eq!(seam(west).len(), 3);
        assert_eq!(seam(west), seam(east));
    }
}
