// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Full-area Automap texture rasterizer and coordinate projection math.

use super::routing::Screen;
use super::state::ScreenState;
use crate::area_loader::{ActiveCampaign, WfcPieceEntity};
use crate::gltf_avatar::spec_half_extents;
use crate::hud::minimap_math::{
    Footprint, classify_point_visibility, shade_fog_pixel, terrain_color_with_slope,
};
use crate::session::{GameSession, Occluder};
use crate::terrain_render::ActiveTerrainState;
use acrux_domain::areas::{AreaDefinition, AreaGenerator, DungeonWfcConfig};
use acrux_domain::automap::AreaExploration;
use acrux_domain::models::ModelDatabase;
use acrux_domain::types::ContentId;
use acrux_terrain::{TerrainSampler, generate_wfc_dungeon, road_mask, water_elevation_at};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_egui::egui;
use std::collections::BTreeMap;

/// Resolution of the square full-area automap texture in texels.
pub const AUTOMAP_TEXTURE_PX: u32 = 512;

/// Minimum half-span in meters when rendering an outdoor area without bounds.
pub const AUTOMAP_MIN_HALF_SPAN_M: f32 = 80.0;

const VOID_COLOR: [u8; 4] = [14, 14, 18, 255];
const FLOOR_COLOR: [u8; 4] = [104, 98, 90, 255];
const WALL_COLOR: [u8; 4] = [196, 188, 170, 255];
const WALL_HALF_HEIGHT_M: f32 = 0.5;

/// Cached GPU texture and metadata for the full-area Automap window.
#[derive(Resource, Debug, Default)]
pub struct AutomapRenderState {
    /// Handle to the `512 x 512` RGBA map texture.
    pub image_handle: Option<Handle<Image>>,
    /// Registered `egui` texture identifier.
    pub egui_texture_id: Option<egui::TextureId>,
    /// Area currently rasterized into `image_handle`.
    pub area_id: Option<ContentId>,
    /// Dungeon floor level currently rasterized.
    pub floor_level: i32,
    /// World `[min_x, min_z, max_x, max_z]` bounding box of the rasterized image.
    pub world_bounds: [f32; 4],
    /// Exploration revision last rasterized.
    pub explored_revision: u64,
    /// Whether fog of war was enabled for the last rasterization.
    pub fog_enabled: bool,
    /// Quantized `[x, z]` positions (1 m grid) of active viewers last rasterized.
    pub viewer_cells: Vec<(i32, i32)>,
    /// Cached `(floors, walls)` footprints per `(area_id, floor_level)` for `DungeonWfc` areas.
    pub dungeon_cache: BTreeMap<(ContentId, i32), (Vec<Footprint>, Vec<Footprint>)>,
}

/// Computes the pixels-per-meter scale for a given `bounds`, `zoom`, and `canvas_rect`.
#[must_use]
pub fn automap_ppm(bounds: [f32; 4], zoom: f32, canvas_rect: egui::Rect) -> f32 {
    let span_x = (bounds[2] - bounds[0]).max(1.0);
    let span_z = (bounds[3] - bounds[1]).max(1.0);
    let base = (canvas_rect.width() / span_x).min(canvas_rect.height() / span_z);
    base * zoom.clamp(0.5, 4.0)
}

/// Projects a world `[x, z]` point in meters onto the `egui` automap canvas.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::{canvas_to_world, world_to_canvas};
/// use bevy_egui::egui;
///
/// let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 400.0));
/// let bounds = [-80.0, -80.0, 80.0, 80.0];
/// let screen = world_to_canvas([12.0, -8.0], [0.0, 0.0], 1.0, bounds, rect);
/// let world = canvas_to_world(screen, [0.0, 0.0], 1.0, bounds, rect);
/// assert!((world[0] - 12.0).abs() < 1e-4);
/// assert!((world[1] + 8.0).abs() < 1e-4);
/// ```
#[must_use]
pub fn world_to_canvas(
    world_xz: [f32; 2],
    view_center: [f32; 2],
    zoom: f32,
    bounds: [f32; 4],
    canvas_rect: egui::Rect,
) -> egui::Pos2 {
    let ppm = automap_ppm(bounds, zoom, canvas_rect);
    let center = canvas_rect.center();
    egui::pos2(
        center.x + (world_xz[0] - view_center[0]) * ppm,
        center.y + (world_xz[1] - view_center[1]) * ppm,
    )
}

/// Unprojects an `egui` canvas position back into world `[x, z]` meters.
#[must_use]
pub fn canvas_to_world(
    pos: egui::Pos2,
    view_center: [f32; 2],
    zoom: f32,
    bounds: [f32; 4],
    canvas_rect: egui::Rect,
) -> [f32; 2] {
    let ppm = automap_ppm(bounds, zoom, canvas_rect).max(1e-4);
    let center = canvas_rect.center();
    [
        view_center[0] + (pos.x - center.x) / ppm,
        view_center[1] + (pos.y - center.y) / ppm,
    ]
}

/// Computes the world `[min_x, min_z, max_x, max_z]` bounding box to rasterize for an area.
#[must_use]
pub fn compute_area_bounds(
    area: Option<&AreaDefinition>,
    area_exp: Option<&AreaExploration>,
    fallback_center: [f32; 2],
) -> [f32; 4] {
    let mut bounds = match area.map(|a| &a.generator) {
        Some(AreaGenerator::DungeonWfc(cfg)) => {
            let hx = cfg.grid_bounds[0].max(1) as f32 * cfg.tile_size_m * 0.5 + 8.0;
            let hz = cfg.grid_bounds[2].max(1) as f32 * cfg.tile_size_m * 0.5 + 8.0;
            [-hx, -hz, hx, hz]
        }
        _ => [
            fallback_center[0] - AUTOMAP_MIN_HALF_SPAN_M,
            fallback_center[1] - AUTOMAP_MIN_HALF_SPAN_M,
            fallback_center[0] + AUTOMAP_MIN_HALF_SPAN_M,
            fallback_center[1] + AUTOMAP_MIN_HALF_SPAN_M,
        ],
    };
    if let Some([rx0, rz0, rx1, rz1]) = area_exp.and_then(|e| e.revealed_bounds) {
        let pad = 32.0;
        bounds[0] = bounds[0].min(rx0 - pad);
        bounds[1] = bounds[1].min(rz0 - pad);
        bounds[2] = bounds[2].max(rx1 + pad);
        bounds[3] = bounds[3].max(rz1 + pad);
    }
    bounds
}

/// Applies any pending `"Show on Map"` focus request or initializes defaults on [`ScreenState`].
pub fn apply_automap_focus(
    state: &mut ScreenState,
    current_area: Option<&ContentId>,
    lead_pos: [f32; 2],
    lead_floor: i32,
) {
    if let Some((area_id, pos)) = state.automap_focus.take() {
        state.automap_area = Some(area_id);
        state.automap_floor = 0;
        state.automap_pan = pos;
        state.automap_zoom = 1.5;
    } else if state.automap_area.is_none() {
        state.automap_area = current_area.cloned();
        state.automap_floor = lead_floor;
        state.automap_pan = lead_pos;
    }
}

/// Allocates the `512 x 512` RGBA texture used by the full-area Automap screen.
/// Skips GPU allocation cleanly in headless apps without `Assets<Image>`.
pub fn setup_automap_render(mut commands: Commands, images: Option<ResMut<Assets<Image>>>) {
    let Some(mut images) = images else {
        return;
    };
    let data = vec![0u8; (AUTOMAP_TEXTURE_PX * AUTOMAP_TEXTURE_PX * 4) as usize];
    let image = Image::new(
        Extent3d {
            width: AUTOMAP_TEXTURE_PX,
            height: AUTOMAP_TEXTURE_PX,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    let handle = images.add(image);
    commands.insert_resource(AutomapRenderState {
        image_handle: Some(handle),
        ..default()
    });
}

/// Re-rasterizes the full-area Automap texture when area, floor, or exploration changes.
#[allow(clippy::too_many_arguments)]
pub fn sync_automap_texture(
    mut state: ResMut<ScreenState>,
    mut render: ResMut<AutomapRenderState>,
    session: Res<GameSession>,
    campaign: Option<Res<ActiveCampaign>>,
    terrain: Option<Res<ActiveTerrainState>>,
    pieces: Query<(&Transform, Option<&Occluder>), With<WfcPieceEntity>>,
    mut images: ResMut<Assets<Image>>,
) {
    if !state.stack.screens().contains(&Screen::Automap) {
        return;
    }
    let Some(party) = session.0.party() else {
        return;
    };
    let lead = party.lead();
    let lead_pos = [lead.position.x(), lead.position.z()];
    let lead_floor = session.0.floor_for_y(lead.position.y());
    apply_automap_focus(&mut state, session.0.area_id(), lead_pos, lead_floor);

    let Some(area_id) = state.automap_area.clone() else {
        return;
    };
    let floor = state.automap_floor;
    let rev = session.0.automap().explored_revision;
    let fog_enabled = session.0.automap_config().fog_of_war_enabled;
    let is_current_area = session.0.area_id() == Some(&area_id);
    let active_viewers: Vec<Vec2> = if is_current_area {
        party
            .members()
            .iter()
            .filter(|m| m.hp > 0)
            .map(|m| Vec2::new(m.position.x(), m.position.z()))
            .collect()
    } else {
        Vec::new()
    };
    let viewer_cells: Vec<(i32, i32)> = active_viewers
        .iter()
        .map(|v| (v.x.round() as i32, v.y.round() as i32))
        .collect();

    if render.area_id.as_ref() == Some(&area_id)
        && render.floor_level == floor
        && render.explored_revision == rev
        && render.fog_enabled == fog_enabled
        && render.viewer_cells == viewer_cells
    {
        return;
    }

    let area_def = campaign.as_ref().and_then(|c| c.database.area(&area_id));
    let area_exp = session.0.automap().areas.get(&area_id);
    let fallback_center = if is_current_area {
        lead_pos
    } else if let Some([rx0, rz0, rx1, rz1]) = area_exp.and_then(|e| e.revealed_bounds) {
        [(rx0 + rx1) * 0.5, (rz0 + rz1) * 0.5]
    } else if let Some(wp) = area_def.and_then(|a| {
        a.waypoints
            .iter()
            .find(|w| w.id.as_str() == "party_spawn")
            .or_else(|| a.waypoints.first())
    }) {
        [wp.position.x(), wp.position.z()]
    } else {
        [0.0, 0.0]
    };
    let bounds = compute_area_bounds(area_def, area_exp, fallback_center);

    let cfg = session.0.automap_config();
    let pixels = match area_def.map(|a| &a.generator) {
        Some(AreaGenerator::DungeonWfc(wfc)) => {
            let cache_key = (area_id.clone(), floor);
            let (floors, walls) = if is_current_area {
                let mut floors = Vec::new();
                let mut walls = Vec::new();
                for (transform, occluder) in &pieces {
                    let height = transform.translation.y - floor as f32 * wfc.level_height_m;
                    if height.abs() > wfc.level_height_m * 0.5 {
                        continue;
                    }
                    let center = Vec2::new(transform.translation.x, transform.translation.z);
                    let yaw_rad = transform.rotation.to_euler(EulerRot::YXZ).0;
                    floors.push(Footprint {
                        center,
                        yaw_rad,
                        half_extents: Vec2::splat(wfc.tile_size_m * 0.5),
                    });
                    if let Some(solid) = occluder
                        && solid.half_extents.y > WALL_HALF_HEIGHT_M
                    {
                        walls.push(Footprint {
                            center,
                            yaw_rad,
                            half_extents: Vec2::new(solid.half_extents.x, solid.half_extents.z),
                        });
                    }
                }
                if !floors.is_empty() {
                    render
                        .dungeon_cache
                        .insert(cache_key, (floors.clone(), walls.clone()));
                }
                (floors, walls)
            } else if let Some(cached) = render.dungeon_cache.get(&cache_key) {
                cached.clone()
            } else if let Some(models) = campaign.as_ref().map(|c| &c.database.models) {
                let built = dungeon_footprints_from_wfc(wfc, models, floor);
                render.dungeon_cache.insert(cache_key, built.clone());
                built
            } else {
                (Vec::new(), Vec::new())
            };
            rasterize_indoor_bounds(
                bounds,
                &floors,
                &walls,
                area_exp,
                floor,
                &active_viewers,
                cfg.indoor_reveal_radius_m,
                fog_enabled,
            )
        }
        Some(AreaGenerator::Outdoor(outdoor_cfg)) => {
            let active_sampler = if is_current_area {
                terrain.as_ref().and_then(|t| t.sampler.clone())
            } else {
                None
            };
            if let Some(sampler) = active_sampler {
                rasterize_outdoor_bounds(
                    bounds,
                    &sampler,
                    area_exp,
                    floor,
                    &active_viewers,
                    cfg.outdoor_reveal_radius_m,
                    fog_enabled,
                )
            } else if let Ok(sampler) = TerrainSampler::new(outdoor_cfg.clone()) {
                rasterize_outdoor_bounds(
                    bounds,
                    &sampler,
                    area_exp,
                    floor,
                    &active_viewers,
                    cfg.outdoor_reveal_radius_m,
                    fog_enabled,
                )
            } else {
                rasterize_indoor_bounds(
                    bounds,
                    &[],
                    &[],
                    area_exp,
                    floor,
                    &active_viewers,
                    cfg.outdoor_reveal_radius_m,
                    fog_enabled,
                )
            }
        }
        None => rasterize_indoor_bounds(
            bounds,
            &[],
            &[],
            area_exp,
            floor,
            &active_viewers,
            cfg.outdoor_reveal_radius_m,
            fog_enabled,
        ),
    };

    if let Some(ref handle) = render.image_handle
        && let Some(mut image) = images.get_mut(handle)
    {
        image.data = Some(pixels);
    }
    render.area_id = Some(area_id);
    render.floor_level = floor;
    render.world_bounds = bounds;
    render.explored_revision = rev;
    render.fog_enabled = fog_enabled;
    render.viewer_cells = viewer_cells;
}

/// Deterministically reconstructs floor and wall footprints for a `DungeonWfc` floor
/// so previously visited dungeons render full room and wall geometry on the Automap.
pub(crate) fn dungeon_footprints_from_wfc(
    wfc: &DungeonWfcConfig,
    models: &ModelDatabase,
    floor: i32,
) -> (Vec<Footprint>, Vec<Footprint>) {
    let Ok(layout) = generate_wfc_dungeon(wfc) else {
        return (Vec::new(), Vec::new());
    };
    let mut floors = Vec::new();
    let mut walls = Vec::new();
    for piece in &layout.pieces {
        let height = piece.world_pos[1] - floor as f32 * wfc.level_height_m;
        if height.abs() > wfc.level_height_m * 0.5 {
            continue;
        }
        let center = Vec2::new(piece.world_pos[0], piece.world_pos[2]);
        let yaw_rad = piece.rotation_y_rad;
        floors.push(Footprint {
            center,
            yaw_rad,
            half_extents: Vec2::splat(wfc.tile_size_m * 0.5),
        });
        if let Some(model_def) = models.get(&piece.model_id)
            && let Some(half_extents) = spec_half_extents(&model_def.collider)
            && half_extents.y > WALL_HALF_HEIGHT_M
        {
            walls.push(Footprint {
                center,
                yaw_rad,
                half_extents: Vec2::new(half_extents.x, half_extents.z),
            });
        }
    }
    (floors, walls)
}

fn bounds_texel(col: u32, row: u32, bounds: [f32; 4]) -> Vec2 {
    let step_x = (bounds[2] - bounds[0]) / AUTOMAP_TEXTURE_PX as f32;
    let step_z = (bounds[3] - bounds[1]) / AUTOMAP_TEXTURE_PX as f32;
    Vec2::new(
        bounds[0] + (col as f32 + 0.5) * step_x,
        bounds[1] + (row as f32 + 0.5) * step_z,
    )
}

#[allow(clippy::too_many_arguments)]
fn rasterize_outdoor_bounds(
    bounds: [f32; 4],
    sampler: &TerrainSampler,
    area_exp: Option<&AreaExploration>,
    floor: i32,
    active_viewers: &[Vec2],
    sight_radius_m: f32,
    fog_enabled: bool,
) -> Vec<u8> {
    let side = AUTOMAP_TEXTURE_PX as usize;
    let heights: Vec<(Vec2, f32)> = (0..AUTOMAP_TEXTURE_PX * AUTOMAP_TEXTURE_PX)
        .map(|i| {
            let at = bounds_texel(i % AUTOMAP_TEXTURE_PX, i / AUTOMAP_TEXTURE_PX, bounds);
            (at, sampler.sample_height(at.x, at.y))
        })
        .collect();
    let stamps = &sampler.config().stamps;
    let step_x = ((bounds[2] - bounds[0]) / AUTOMAP_TEXTURE_PX as f32).max(0.1);
    let step_z = ((bounds[3] - bounds[1]) / AUTOMAP_TEXTURE_PX as f32).max(0.1);
    let mut data = Vec::with_capacity(heights.len() * 4);
    for (i, &(at, height)) in heights.iter().enumerate() {
        let col = i % side;
        let row = i / side;
        let east = if col + 1 < side {
            heights[i + 1].1
        } else {
            height
        };
        let south = if row + 1 < side {
            heights[i + side].1
        } else {
            height
        };
        let south_east = if col + 1 < side && row + 1 < side {
            heights[i + side + 1].1
        } else {
            height
        };
        let grad = ((east - height) / step_x).hypot((south - height) / step_z);
        let slope_deg = grad.atan().to_degrees();
        let base = terrain_color_with_slope(
            height,
            water_elevation_at(at.x, at.y, stamps),
            road_mask(at.x, at.y, stamps),
            south_east - height,
            slope_deg,
        );
        let tier = classify_point_visibility(
            at,
            area_exp,
            floor,
            active_viewers,
            sight_radius_m,
            fog_enabled,
        );
        data.extend(shade_fog_pixel(base, tier));
    }
    data
}

#[allow(clippy::too_many_arguments)]
fn rasterize_indoor_bounds(
    bounds: [f32; 4],
    floors: &[Footprint],
    walls: &[Footprint],
    area_exp: Option<&AreaExploration>,
    floor: i32,
    active_viewers: &[Vec2],
    sight_radius_m: f32,
    fog_enabled: bool,
) -> Vec<u8> {
    (0..AUTOMAP_TEXTURE_PX * AUTOMAP_TEXTURE_PX)
        .flat_map(|i| {
            let at = bounds_texel(i % AUTOMAP_TEXTURE_PX, i / AUTOMAP_TEXTURE_PX, bounds);
            let base = if walls.iter().any(|f| f.contains(at)) {
                WALL_COLOR
            } else if floors.iter().any(|f| f.contains(at)) || floors.is_empty() {
                FLOOR_COLOR
            } else {
                VOID_COLOR
            };
            let tier = classify_point_visibility(
                at,
                area_exp,
                floor,
                active_viewers,
                sight_radius_m,
                fog_enabled,
            );
            shade_fog_pixel(base, tier)
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_automap_pan_zoom_screen_world_roundtrip() {
        let rect = egui::Rect::from_min_size(egui::pos2(40.0, 80.0), egui::vec2(520.0, 480.0));
        let bounds = [-100.0, -80.0, 100.0, 80.0];
        let cases = [
            ([0.0, 0.0], 1.0, [15.5, -22.25]),
            ([25.0, -10.0], 2.5, [-40.0, 35.0]),
            ([-30.0, 40.0], 0.5, [60.0, -50.0]),
        ];
        for (pan, zoom, world) in cases {
            let screen = world_to_canvas(world, pan, zoom, bounds, rect);
            let roundtrip = canvas_to_world(screen, pan, zoom, bounds, rect);
            assert!(
                (roundtrip[0] - world[0]).abs() < 1e-3 && (roundtrip[1] - world[1]).abs() < 1e-3,
                "pan={pan:?} zoom={zoom} world={world:?} got={roundtrip:?}"
            );
        }
    }

    #[test]
    fn test_automap_focus_centers_on_requested_area_and_position() {
        let mut state = ScreenState::default();
        let current = ContentId::new("outdoor_meadow").expect("id");
        let target_area = ContentId::new("dungeon_crypt").expect("id");
        state.automap_focus = Some((target_area.clone(), [42.0, -18.0]));
        apply_automap_focus(&mut state, Some(&current), [0.0, 0.0], 0);
        assert_eq!(state.automap_area, Some(target_area));
        assert_eq!(state.automap_pan, [42.0, -18.0]);
        assert!(state.automap_focus.is_none());
    }

    #[test]
    fn test_dungeon_footprints_from_wfc_rebuilds_previously_visited_dungeon() {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
        let db = acrux_sdk::ContentDatabase::load_campaign(&root).expect("load campaign");
        let crypt_id = ContentId::new("dungeon_crypt").expect("id");
        let area = db.area(&crypt_id).expect("dungeon_crypt");
        let AreaGenerator::DungeonWfc(wfc) = &area.generator else {
            panic!("expected DungeonWfc");
        };
        let (floors, walls) = dungeon_footprints_from_wfc(wfc, &db.models, 0);
        assert!(
            !floors.is_empty(),
            "rebuilt dungeon should have floor tiles"
        );
        assert!(
            !walls.is_empty(),
            "rebuilt dungeon should have wall occluders"
        );
    }
}
