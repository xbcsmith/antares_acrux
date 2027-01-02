// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Pure minimap projection and rasterization math.
//!
//! Orientation: the map is north-up, where **north is world `-Z`** and east is
//! world `+X` (the same convention as the dungeon kit face sockets). Ground
//! positions are `Vec2(world_x, world_z)`; panel positions are pixels from the
//! top-left corner, so world `+X` maps to screen right and world `+Z` to screen
//! down.

use super::minimap::MarkerStyle;
use acrux_domain::automap::{AreaExploration, VisibilityTier, cell_to_chunk_bit, world_to_cell};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::types::DisplayUnit;
use bevy::math::Vec2;

/// Color rendered for unexplored fog-of-war texels.
pub const FOG_UNEXPLORED_COLOR: [u8; 4] = [10, 10, 14, 255];

/// Brightness multiplier applied to previously explored shroud texels.
pub const FOG_SHROUD_MULTIPLIER: f32 = 0.52;

/// Applies three-tier fog-of-war shading to a base RGBA texel.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::{FOG_UNEXPLORED_COLOR, shade_fog_pixel};
/// use acrux_domain::automap::VisibilityTier;
///
/// assert_eq!(shade_fog_pixel([100, 100, 100, 255], VisibilityTier::Unexplored), FOG_UNEXPLORED_COLOR);
/// assert_eq!(shade_fog_pixel([100, 100, 100, 255], VisibilityTier::ActiveVision), [100, 100, 100, 255]);
/// ```
#[must_use]
pub fn shade_fog_pixel(base_rgba: [u8; 4], tier: VisibilityTier) -> [u8; 4] {
    match tier {
        VisibilityTier::Unexplored => FOG_UNEXPLORED_COLOR,
        VisibilityTier::Explored => [
            (f32::from(base_rgba[0]) * FOG_SHROUD_MULTIPLIER).round() as u8,
            (f32::from(base_rgba[1]) * FOG_SHROUD_MULTIPLIER).round() as u8,
            (f32::from(base_rgba[2]) * FOG_SHROUD_MULTIPLIER).round() as u8,
            base_rgba[3],
        ],
        VisibilityTier::ActiveVision => base_rgba,
    }
}

/// Classifies a ground-plane point into [`VisibilityTier`] using persistent
/// exploration memory and active party viewer positions.
#[must_use]
pub fn classify_point_visibility(
    point: Vec2,
    area_exp: Option<&AreaExploration>,
    floor: i32,
    active_viewers: &[Vec2],
    sight_radius_m: f32,
    fog_enabled: bool,
) -> VisibilityTier {
    if !fog_enabled {
        return VisibilityTier::ActiveVision;
    }
    let Some(exp) = area_exp else {
        return VisibilityTier::Unexplored;
    };
    let Some(floor_chunks) = exp.chunks.get(&floor) else {
        return VisibilityTier::Unexplored;
    };
    let (gx, gz) = world_to_cell(point.x, point.y);
    let (chunk_key, word, mask) = cell_to_chunk_bit(gx, gz);
    let explored = floor_chunks
        .get(&chunk_key)
        .is_some_and(|bits| (bits[word] & mask) != 0);
    if !explored {
        return VisibilityTier::Unexplored;
    }
    let r_sq = sight_radius_m * sight_radius_m;
    if active_viewers
        .iter()
        .any(|viewer| viewer.distance_squared(point) <= r_sq)
    {
        VisibilityTier::ActiveVision
    } else {
        VisibilityTier::Explored
    }
}

/// Returns whether a minimap marker should be drawn under `tier`.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap::MarkerStyle;
/// use acrux_client::hud::minimap_math::marker_visible_in_fog;
/// use acrux_domain::automap::VisibilityTier;
/// use acrux_domain::interaction::InteractableKind;
///
/// assert!(!marker_visible_in_fog(
///     MarkerStyle::Interactable(InteractableKind::Monster),
///     VisibilityTier::Explored,
/// ));
/// assert!(marker_visible_in_fog(
///     MarkerStyle::Interactable(InteractableKind::Door),
///     VisibilityTier::Explored,
/// ));
/// ```
#[must_use]
pub const fn marker_visible_in_fog(style: MarkerStyle, tier: VisibilityTier) -> bool {
    match style {
        MarkerStyle::Lead | MarkerStyle::Companion => true,
        MarkerStyle::Interactable(
            InteractableKind::Monster | InteractableKind::GroundItem | InteractableKind::Body,
        ) => matches!(tier, VisibilityTier::ActiveVision),
        MarkerStyle::Interactable(
            InteractableKind::Npc | InteractableKind::Door | InteractableKind::Container,
        ) => matches!(
            tier,
            VisibilityTier::ActiveVision | VisibilityTier::Explored
        ),
    }
}

/// Projects a ground position onto a square panel centered on `center`.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::world_to_minimap;
/// use bevy::math::Vec2;
///
/// // 10 m north (-Z) of the center is above the panel middle.
/// let p = world_to_minimap(Vec2::new(0.0, -10.0), Vec2::ZERO, 3.0, 180.0);
/// assert_eq!(p, Vec2::new(90.0, 60.0));
/// ```
#[must_use]
pub fn world_to_minimap(
    world_xz: Vec2,
    center_xz: Vec2,
    pixels_per_meter: f32,
    panel_px: f32,
) -> Vec2 {
    Vec2::splat(panel_px * 0.5) + (world_xz - center_xz) * pixels_per_meter
}

/// Keeps `position` at least `inset_px` inside the panel.
///
/// Returns the clamped position and whether it had to be moved.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::clamp_to_panel;
/// use bevy::math::Vec2;
///
/// let (p, clamped) = clamp_to_panel(Vec2::new(250.0, 40.0), 180.0, 4.0);
/// assert_eq!(p, Vec2::new(176.0, 40.0));
/// assert!(clamped);
/// ```
#[must_use]
pub fn clamp_to_panel(position: Vec2, panel_px: f32, inset_px: f32) -> (Vec2, bool) {
    let low = inset_px.min(panel_px * 0.5);
    let clamped = position.clamp(Vec2::splat(low), Vec2::splat(panel_px - low));
    (clamped, clamped != position)
}

/// Clockwise screen rotation, in radians, of an up-pointing arrow so that it
/// faces `yaw_rad` (`0` faces world `+Z`, which is south).
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::arrow_rotation;
/// use std::f32::consts::PI;
///
/// assert!((arrow_rotation(PI)).abs() < 1e-6); // facing north: arrow up
/// assert!((arrow_rotation(0.0) - PI).abs() < 1e-6); // facing south: arrow down
/// ```
#[must_use]
pub fn arrow_rotation(yaw_rad: f32) -> f32 {
    std::f32::consts::PI - yaw_rad
}

/// Length in meters and label of the scale bar for a display unit.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::scale_bar;
/// use acrux_domain::types::DisplayUnit;
///
/// assert_eq!(scale_bar(DisplayUnit::Meters), (10.0, "10.0 m".to_string()));
/// assert_eq!(scale_bar(DisplayUnit::Feet), (9.0, "30 ft".to_string()));
/// ```
#[must_use]
pub fn scale_bar(unit: DisplayUnit) -> (f32, String) {
    let meters = match unit {
        DisplayUnit::Meters => 10.0,
        DisplayUnit::Feet => 9.0,
    };
    (meters, unit.format_distance(meters))
}

/// Ground position sampled by texel `(column, row)` of a square map image.
///
/// Row `0` is the north (`-Z`) edge.
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::texel_to_world;
/// use bevy::math::Vec2;
///
/// let p = texel_to_world(0, 0, 4, Vec2::ZERO, 4.0);
/// assert_eq!(p, Vec2::new(-3.0, -3.0));
/// ```
#[must_use]
pub fn texel_to_world(column: u32, row: u32, size: u32, center_xz: Vec2, half_span_m: f32) -> Vec2 {
    let step = 2.0 * half_span_m / size.max(1) as f32;
    center_xz - Vec2::splat(half_span_m) + Vec2::new(column as f32 + 0.5, row as f32 + 0.5) * step
}

/// Rotated rectangle covered by one dungeon piece on the ground plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Footprint {
    /// Center in `(x, z)`.
    pub center: Vec2,
    /// Rotation around `+Y` in radians.
    pub yaw_rad: f32,
    /// Local half extents `(x, z)`.
    pub half_extents: Vec2,
}

impl Footprint {
    /// Returns `true` if the ground position lies inside the rectangle.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::hud::minimap_math::Footprint;
    /// use bevy::math::Vec2;
    ///
    /// let wall = Footprint {
    ///     center: Vec2::ZERO,
    ///     yaw_rad: std::f32::consts::FRAC_PI_2,
    ///     half_extents: Vec2::new(2.0, 0.3),
    /// };
    /// assert!(wall.contains(Vec2::new(0.0, 1.5)));
    /// assert!(!wall.contains(Vec2::new(1.5, 0.0)));
    /// ```
    #[must_use]
    pub fn contains(&self, point: Vec2) -> bool {
        let offset = point - self.center;
        let (sin, cos) = self.yaw_rad.sin_cos();
        let local = Vec2::new(
            cos * offset.x - sin * offset.y,
            sin * offset.x + cos * offset.y,
        );
        local.x.abs() <= self.half_extents.x && local.y.abs() <= self.half_extents.y
    }
}

/// Map color of an outdoor point, shading impassable steep slopes as dark cliff rock.
///
/// `water` is the water surface height there, `road` the road mask in
/// `[0.0, 1.0]`, `rise` the height gained toward the south-east for hill
/// shading, and `slope_deg` the surface slope in degrees (slopes above `36..42`
/// deg blend into dark slate to mark impassable terrain).
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::terrain_color_with_slope;
///
/// let flat = terrain_color_with_slope(2.0, None, 0.0, 0.0, 5.0);
/// let cliff = terrain_color_with_slope(2.0, None, 0.0, 0.0, 50.0);
/// assert!(flat[1] > cliff[1]);
/// ```
#[must_use]
pub fn terrain_color_with_slope(
    height: f32,
    water: Option<f32>,
    road: f32,
    rise: f32,
    slope_deg: f32,
) -> [u8; 4] {
    if let Some(level) = water
        && height < level
    {
        let depth = ((level - height) / 4.0).clamp(0.0, 1.0);
        let shade = 1.0 - 0.45 * depth;
        return rgba([60.0 * shade, 120.0 * shade, 180.0 * shade]);
    }
    let high = (height / 18.0).clamp(0.0, 1.0);
    let low = [62.0, 118.0, 48.0];
    let peak = [110.0, 124.0, 88.0];
    let path = [166.0, 130.0, 86.0];
    let cliff = [64.0, 66.0, 74.0];
    let road = road.clamp(0.0, 1.0);
    let cliff_t = ((slope_deg - 36.0) / 6.0).clamp(0.0, 1.0);
    let shade = (1.0 - rise * 0.25).clamp(0.65, 1.35);
    rgba(std::array::from_fn(|i| {
        let ground = low[i] + (peak[i] - low[i]) * high;
        let walkable = ground + (path[i] - ground) * road;
        let surface = walkable + (cliff[i] - walkable) * cliff_t;
        surface * shade
    }))
}

/// Map color of an outdoor point.
///
/// `water` is the water surface height there, `road` the road mask in
/// `[0.0, 1.0]`, and `rise` the height gained toward the south-east, used for
/// hill shading (light comes from the north-west).
///
/// # Examples
///
/// ```
/// use acrux_client::hud::minimap_math::terrain_color;
///
/// let wet = terrain_color(-2.0, Some(0.0), 0.0, 0.0);
/// assert!(wet[2] > wet[0]);
/// let dry = terrain_color(1.0, None, 0.0, 0.0);
/// assert!(dry[1] > dry[2]);
/// ```
#[must_use]
pub fn terrain_color(height: f32, water: Option<f32>, road: f32, rise: f32) -> [u8; 4] {
    terrain_color_with_slope(height, water, road, rise, 0.0)
}

fn rgba(color: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = color.map(|c| c.clamp(0.0, 255.0) as u8);
    [r, g, b, 255]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_world_to_minimap_east_is_right_and_north_is_up() {
        let center = Vec2::new(100.0, -50.0);
        let middle = world_to_minimap(center, center, 3.0, 180.0);
        let east = world_to_minimap(center + Vec2::X, center, 3.0, 180.0);
        let north = world_to_minimap(center - Vec2::Y, center, 3.0, 180.0);
        assert_eq!(middle, Vec2::splat(90.0));
        assert_eq!(east, Vec2::new(93.0, 90.0));
        assert_eq!(north, Vec2::new(90.0, 87.0));
    }

    #[test]
    fn test_clamp_to_panel_leaves_inside_points_and_clamps_both_axes() {
        let inside = Vec2::new(20.0, 30.0);
        assert_eq!(clamp_to_panel(inside, 180.0, 4.0), (inside, false));
        assert_eq!(
            clamp_to_panel(Vec2::new(-10.0, 999.0), 180.0, 4.0),
            (Vec2::new(4.0, 176.0), true)
        );
    }

    #[test]
    fn test_arrow_rotation_points_along_forward_vector() {
        for yaw in [0.0_f32, 0.7, 2.0, -1.3] {
            let theta = arrow_rotation(yaw);
            // Screen direction of an up arrow rotated clockwise by theta.
            let screen = Vec2::new(theta.sin(), -theta.cos());
            assert!(screen.distance(Vec2::new(yaw.sin(), yaw.cos())) < 1e-5);
        }
    }

    #[test]
    fn test_texel_to_world_spans_the_image() {
        let last = texel_to_world(3, 3, 4, Vec2::new(10.0, 20.0), 4.0);
        assert_eq!(last, Vec2::new(13.0, 23.0));
    }

    #[test]
    fn test_terrain_color_with_slope_marks_impassable_cliffs_darker_than_meadow() {
        let meadow = terrain_color_with_slope(2.5, None, 0.0, 0.0, 4.0);
        let road = terrain_color_with_slope(2.5, None, 1.0, 0.0, 4.0);
        let cliff = terrain_color_with_slope(2.5, None, 0.0, 0.0, 45.0);
        assert!(meadow[1] > meadow[0], "meadow should be green-dominant");
        assert!(road[0] > road[1], "road should be warm earth-dominant");
        assert!(
            cliff[1] < meadow[1] && cliff[0] < road[0],
            "impassable cliff should read darker than walkable meadow and road"
        );
    }

    #[test]
    fn test_shade_fog_pixel_and_marker_visibility_per_tier() {
        let base = [100, 150, 200, 255];
        assert_eq!(
            shade_fog_pixel(base, VisibilityTier::Unexplored),
            FOG_UNEXPLORED_COLOR
        );
        assert_eq!(
            shade_fog_pixel(base, VisibilityTier::Explored),
            [52, 78, 104, 255]
        );
        assert_eq!(shade_fog_pixel(base, VisibilityTier::ActiveVision), base);

        let cases = [
            (MarkerStyle::Lead, VisibilityTier::Unexplored, true),
            (MarkerStyle::Companion, VisibilityTier::Unexplored, true),
            (
                MarkerStyle::Interactable(InteractableKind::Monster),
                VisibilityTier::Unexplored,
                false,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Monster),
                VisibilityTier::Explored,
                false,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Monster),
                VisibilityTier::ActiveVision,
                true,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::GroundItem),
                VisibilityTier::Explored,
                false,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::GroundItem),
                VisibilityTier::ActiveVision,
                true,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Body),
                VisibilityTier::Explored,
                false,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Body),
                VisibilityTier::ActiveVision,
                true,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Door),
                VisibilityTier::Unexplored,
                false,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Door),
                VisibilityTier::Explored,
                true,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Container),
                VisibilityTier::Unexplored,
                false,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Container),
                VisibilityTier::Explored,
                true,
            ),
            (
                MarkerStyle::Interactable(InteractableKind::Npc),
                VisibilityTier::Explored,
                true,
            ),
        ];
        for (style, tier, expected) in cases {
            assert_eq!(
                marker_visible_in_fog(style, tier),
                expected,
                "style={style:?} tier={tier:?}"
            );
        }
    }
}
