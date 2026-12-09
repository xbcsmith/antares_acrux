// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Navigation agent parameters, voxel quantization, and the tile grid.

use crate::NavError;

/// Vertical voxel size in meters. `0.45 m` climb is a whole number of these.
pub const CELL_HEIGHT_M: f32 = 0.05;
/// Horizontal search distance of point queries.
pub const SAMPLE_HORIZONTAL_M: f32 = 1.5;
/// How far above a query point walkable ground is accepted.
pub const SAMPLE_ABOVE_M: f32 = 1.0;
/// How far below a query point walkable ground is accepted.
pub const SAMPLE_BELOW_M: f32 = 1.5;
/// Preference for vertical over horizontal closeness when sampling.
pub const SAMPLE_VERTICAL_PREFERENCE: f32 = 2.0;

/// Horizontal voxels per agent radius.
const CELLS_PER_RADIUS: f32 = 2.0;
/// Absorbs float error so that exactly `walkable_climb` stays climbable.
const CLIMB_EPSILON_M: f32 = 0.001;
/// Vertical bake bounds snap to whole meters so tiles share a voxel lattice.
const VERTICAL_MARGIN_M: f32 = 1.0;

/// Agent dimensions and tile size used for baking.
///
/// # Examples
///
/// ```
/// use acrux_nav::NavConfig;
///
/// let config = NavConfig::default();
/// assert_eq!(config.agent_radius, 0.4);
/// assert_eq!(config.tile_size(), 16.0);
/// assert!(config.validate().is_ok());
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavConfig {
    /// Agent cylinder radius in meters.
    pub agent_radius: f32,
    /// Agent cylinder height in meters.
    pub agent_height: f32,
    /// Steepest walkable slope in degrees.
    pub max_slope_deg: f32,
    /// Highest step an agent walks up or down in meters.
    pub walkable_climb: f32,
    /// Requested tile edge length in meters, rounded to whole voxels.
    pub tile_size_m: f32,
}

impl Default for NavConfig {
    fn default() -> Self {
        Self {
            agent_radius: 0.4,
            agent_height: 1.8,
            max_slope_deg: 42.0,
            walkable_climb: 0.45,
            tile_size_m: 16.0,
        }
    }
}

/// Integer coordinate of a navigation tile on the `XZ` plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TileCoord {
    /// Tile index along `+X`.
    pub x: i32,
    /// Tile index along `+Z`.
    pub z: i32,
}

impl TileCoord {
    /// This tile and its eight neighbors.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::TileCoord;
    ///
    /// assert_eq!(TileCoord { x: 0, z: 0 }.neighborhood().count(), 9);
    /// ```
    pub fn neighborhood(self) -> impl Iterator<Item = Self> {
        (-1..=1).flat_map(move |dx| {
            (-1..=1).map(move |dz| Self {
                x: self.x + dx,
                z: self.z + dz,
            })
        })
    }
}

impl NavConfig {
    /// Checks that every dimension is positive and the slope is below 90 degrees.
    ///
    /// # Errors
    ///
    /// Returns [`NavError::InvalidConfig`] naming the first bad field.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::NavConfig;
    ///
    /// let config = NavConfig { agent_radius: 0.0, ..NavConfig::default() };
    /// assert!(config.validate().is_err());
    /// ```
    pub fn validate(&self) -> Result<(), NavError> {
        let positive = |value: f32| value.is_finite() && value > 0.0;
        let checks = [
            (positive(self.agent_radius), "agent_radius"),
            (positive(self.agent_height), "agent_height"),
            (
                positive(self.max_slope_deg) && self.max_slope_deg < 90.0,
                "max_slope_deg",
            ),
            (
                self.walkable_climb.is_finite() && self.walkable_climb >= 0.0,
                "walkable_climb",
            ),
            (
                positive(self.tile_size_m) && self.tile_size_m >= self.agent_radius * 4.0,
                "tile_size_m",
            ),
        ];
        match checks.iter().find(|(ok, _)| !ok) {
            Some((_, field)) => Err(NavError::InvalidConfig((*field).to_string())),
            None => Ok(()),
        }
    }

    /// Horizontal voxel size in meters.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(acrux_nav::NavConfig::default().cell_size(), 0.2);
    /// ```
    #[must_use]
    pub fn cell_size(&self) -> f32 {
        self.agent_radius / CELLS_PER_RADIUS
    }

    /// Tile edge length in whole voxels.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(acrux_nav::NavConfig::default().tile_cells(), 80);
    /// ```
    #[must_use]
    pub fn tile_cells(&self) -> u16 {
        (self.tile_size_m / self.cell_size())
            .round()
            .clamp(1.0, 1024.0) as u16
    }

    /// Actual tile edge length in meters.
    ///
    /// # Examples
    ///
    /// ```
    /// assert_eq!(acrux_nav::NavConfig::default().tile_size(), 16.0);
    /// ```
    #[must_use]
    pub fn tile_size(&self) -> f32 {
        f32::from(self.tile_cells()) * self.cell_size()
    }

    /// Width in meters of the overlap voxelized around each tile.
    ///
    /// # Examples
    ///
    /// ```
    /// assert!((acrux_nav::NavConfig::default().border_m() - 1.0).abs() < 1e-5);
    /// ```
    #[must_use]
    pub fn border_m(&self) -> f32 {
        // Recast reserves `walkable_radius + 3` cells.
        (CELLS_PER_RADIUS + 3.0) * self.cell_size()
    }

    /// Climb passed to Recast, which floors it to whole voxels.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::{CELL_HEIGHT_M, NavConfig};
    ///
    /// let voxels = NavConfig::default().recast_climb() / CELL_HEIGHT_M;
    /// assert_eq!(voxels.floor(), 9.0);
    /// ```
    #[must_use]
    pub fn recast_climb(&self) -> f32 {
        self.walkable_climb + CLIMB_EPSILON_M
    }

    /// Tile containing the horizontal point `(x, z)`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::{NavConfig, TileCoord};
    ///
    /// let tile = NavConfig::default().tile_of(-0.5, 17.0);
    /// assert_eq!(tile, TileCoord { x: -1, z: 1 });
    /// ```
    #[must_use]
    pub fn tile_of(&self, x: f32, z: f32) -> TileCoord {
        let size = self.tile_size();
        TileCoord {
            x: (x / size).floor() as i32,
            z: (z / size).floor() as i32,
        }
    }

    /// `[min_x, min_z, max_x, max_z]` of a tile in meters.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::{NavConfig, TileCoord};
    ///
    /// let bounds = NavConfig::default().tile_bounds(TileCoord { x: 1, z: 0 });
    /// assert_eq!(bounds, [16.0, 0.0, 32.0, 16.0]);
    /// ```
    #[must_use]
    pub fn tile_bounds(&self, coord: TileCoord) -> [f32; 4] {
        let size = self.tile_size();
        let (x, z) = (coord.x as f32 * size, coord.z as f32 * size);
        [
            x,
            z,
            (coord.x + 1) as f32 * size,
            (coord.z + 1) as f32 * size,
        ]
    }

    /// Tiles whose bake volume (tile plus border) overlaps a horizontal box.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::NavConfig;
    ///
    /// let config = NavConfig::default();
    /// assert_eq!(config.tiles_touching([7.0, 7.0], [9.0, 9.0]).len(), 1);
    /// // Within the border of the next tile, so both must be baked.
    /// assert_eq!(config.tiles_touching([7.0, 7.0], [15.5, 9.0]).len(), 2);
    /// ```
    #[must_use]
    pub fn tiles_touching(&self, min: [f32; 2], max: [f32; 2]) -> Vec<TileCoord> {
        let border = self.border_m();
        let low = self.tile_of(min[0] - border, min[1] - border);
        let high = self.tile_of(max[0] + border, max[1] + border);
        (low.x..=high.x)
            .flat_map(|x| (low.z..=high.z).map(move |z| TileCoord { x, z }))
            .collect()
    }

    /// Voxelization volume of a tile for geometry spanning `min_y..max_y`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_nav::{NavConfig, TileCoord};
    ///
    /// let (min, max) = NavConfig::default().bake_bounds(TileCoord { x: 0, z: 0 }, 0.3, 4.0);
    /// assert_eq!(min[1], -1.0);
    /// assert!(max[1] >= 4.0 + 1.8);
    /// ```
    #[must_use]
    pub fn bake_bounds(&self, coord: TileCoord, min_y: f32, max_y: f32) -> ([f32; 3], [f32; 3]) {
        let [min_x, min_z, max_x, max_z] = self.tile_bounds(coord);
        let border = self.border_m();
        (
            [
                min_x - border,
                min_y.floor() - VERTICAL_MARGIN_M,
                min_z - border,
            ],
            [
                max_x + border,
                (max_y + self.agent_height).ceil() + VERTICAL_MARGIN_M,
                max_z + border,
            ],
        )
    }
}
