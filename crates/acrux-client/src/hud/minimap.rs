// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! North-up minimap centered on the Lead Character.
//!
//! The terrain or dungeon layout is rasterized into an [`Image`] covering
//! slightly more than the visible area. The image slides under the viewport as
//! the lead walks and is regenerated only after the lead strays
//! [`REGENERATE_DISTANCE_M`] from its center or the area changes. See
//! [`super::minimap_math`] for the orientation convention.

use super::minimap_math::{
    Footprint, arrow_rotation, clamp_to_panel, scale_bar, terrain_color_with_slope, texel_to_world,
    world_to_minimap,
};
use super::{MUTED_TEXT_COLOR, SCREEN_MARGIN_PX, TEXT_COLOR, label, panel};
use crate::area_loader::{ActiveCampaign, WfcPieceEntity};
use crate::session::{GameSession, InteractableEntity, Occluder};
use crate::terrain_render::ActiveTerrainState;
use acrux_domain::areas::AreaGenerator;
use acrux_domain::interaction::InteractableKind;
use acrux_domain::types::{ContentId, DisplayUnit, EntityUid};
use acrux_terrain::{TerrainSampler, road_mask, water_elevation_at};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::HashMap;
use std::sync::Arc;

/// Side of the square map viewport in logical pixels.
pub const PANEL_PX: f32 = 180.0;
/// Distance from the lead to each viewport edge in meters.
pub const VIEW_RADIUS_M: f32 = 30.0;
/// How far the lead may stray from the image center before it is redrawn.
pub const REGENERATE_DISTANCE_M: f32 = 5.0;

const PIXELS_PER_METER: f32 = PANEL_PX / (2.0 * VIEW_RADIUS_M);
const IMAGE_HALF_SPAN_M: f32 = VIEW_RADIUS_M + REGENERATE_DISTANCE_M + 1.0;
const TEXTURE_PX: u32 = 96;
const DEFAULT_TILE_M: f32 = 4.0;
const DEFAULT_LEVEL_M: f32 = 4.0;
/// Colliders taller than this half height are drawn as walls.
const WALL_HALF_HEIGHT_M: f32 = 0.5;
const VOID_COLOR: [u8; 4] = [14, 14, 18, 255];
const FLOOR_COLOR: [u8; 4] = [104, 98, 90, 255];
const WALL_COLOR: [u8; 4] = [196, 188, 170, 255];

/// The sliding map image node.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct MinimapImage;

/// The clipped map viewport that holds the image and markers.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct MinimapViewport;

/// What a minimap marker represents.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkerStyle {
    /// The Lead Character, drawn with a facing pointer.
    Lead,
    /// Another party member, clamped to the map edge when out of view.
    Companion,
    /// A world interactable, shown only while in view.
    Interactable(InteractableKind),
}

impl MarkerStyle {
    /// Marker fill color.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::hud::minimap::MarkerStyle;
    /// use acrux_domain::interaction::InteractableKind;
    ///
    /// let monster = MarkerStyle::Interactable(InteractableKind::Monster);
    /// assert_ne!(monster.color(), MarkerStyle::Lead.color());
    /// ```
    #[must_use]
    pub const fn color(self) -> Color {
        match self {
            Self::Lead => Color::srgb(1.0, 0.95, 0.35),
            Self::Companion => Color::srgb(0.35, 0.80, 1.0),
            Self::Interactable(InteractableKind::Npc) => Color::srgb(0.35, 0.90, 0.40),
            Self::Interactable(InteractableKind::Monster) => Color::srgb(0.95, 0.22, 0.18),
            Self::Interactable(InteractableKind::Door) => Color::srgb(0.72, 0.46, 0.22),
            Self::Interactable(InteractableKind::Container) => Color::srgb(0.95, 0.62, 0.12),
            Self::Interactable(InteractableKind::GroundItem) => Color::srgb(0.86, 0.45, 0.95),
            Self::Interactable(InteractableKind::Body) => Color::srgb(0.55, 0.55, 0.55),
        }
    }

    const fn size_px(self) -> f32 {
        match self {
            Self::Lead => 10.0,
            Self::Companion => 7.0,
            Self::Interactable(_) => 6.0,
        }
    }
}

/// Identifies the content the current map image was drawn from.
#[derive(Debug, Clone, PartialEq)]
struct SourceKey {
    area: Option<ContentId>,
    sampler: usize,
    pieces: usize,
    level: i32,
}

/// Cached minimap image placement and marker entities.
#[derive(Resource, Debug, Default)]
pub struct MinimapState {
    source: Option<SourceKey>,
    /// Ground position at the center of the current image.
    pub image_center: Vec2,
    /// Number of times the image has been rasterized.
    pub generation: u32,
    markers: HashMap<(EntityUid, MarkerStyle), Entity>,
}

pub(super) fn spawn(root: &mut ChildSpawnerCommands, unit: DisplayUnit) {
    let (scale_m, scale_text) = scale_bar(unit);
    root.spawn(panel(Node {
        right: Val::Px(SCREEN_MARGIN_PX),
        top: Val::Px(SCREEN_MARGIN_PX),
        flex_direction: FlexDirection::Column,
        row_gap: Val::Px(4.0),
        ..default()
    }))
    .with_children(|frame| {
        frame
            .spawn((
                MinimapViewport,
                Node {
                    width: Val::Px(PANEL_PX),
                    height: Val::Px(PANEL_PX),
                    overflow: Overflow::clip(),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.055, 0.055, 0.07)),
            ))
            .with_children(|viewport| {
                viewport.spawn((
                    MinimapImage,
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Px(2.0 * IMAGE_HALF_SPAN_M * PIXELS_PER_METER),
                        height: Val::Px(2.0 * IMAGE_HALF_SPAN_M * PIXELS_PER_METER),
                        display: Display::None,
                        ..default()
                    },
                ));
                viewport.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(PANEL_PX * 0.5 - 4.0),
                        top: Val::Px(2.0),
                        ..default()
                    },
                    ZIndex(3),
                    label("N", 12.0, TEXT_COLOR),
                ));
            });
        frame
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(6.0),
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    Node {
                        width: Val::Px(scale_m * PIXELS_PER_METER),
                        height: Val::Px(3.0),
                        ..default()
                    },
                    BackgroundColor(TEXT_COLOR),
                ));
                row.spawn(label(scale_text, 11.0, MUTED_TEXT_COLOR));
            });
    });
}

fn lead_ground_position(session: &GameSession) -> Option<(Vec2, f32)> {
    let position = session.0.party()?.lead().position;
    Some((Vec2::new(position.x(), position.z()), position.y()))
}

fn outdoor_pixels(sampler: &TerrainSampler, center: Vec2) -> Vec<u8> {
    let heights: Vec<(Vec2, f32)> = (0..TEXTURE_PX * TEXTURE_PX)
        .map(|i| {
            let at = texel_to_world(
                i % TEXTURE_PX,
                i / TEXTURE_PX,
                TEXTURE_PX,
                center,
                IMAGE_HALF_SPAN_M,
            );
            (at, sampler.sample_height(at.x, at.y))
        })
        .collect();
    let stamps = &sampler.config().stamps;
    let side = TEXTURE_PX as usize;
    let texel_step_m = 2.0 * IMAGE_HALF_SPAN_M / TEXTURE_PX as f32;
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
        let grad = ((east - height) / texel_step_m).hypot((south - height) / texel_step_m);
        let slope_deg = grad.atan().to_degrees();
        data.extend(terrain_color_with_slope(
            height,
            water_elevation_at(at.x, at.y, stamps),
            road_mask(at.x, at.y, stamps),
            south_east - height,
            slope_deg,
        ));
    }
    data
}

fn indoor_pixels(floors: &[Footprint], walls: &[Footprint], center: Vec2) -> Vec<u8> {
    (0..TEXTURE_PX * TEXTURE_PX)
        .flat_map(|i| {
            let at = texel_to_world(
                i % TEXTURE_PX,
                i / TEXTURE_PX,
                TEXTURE_PX,
                center,
                IMAGE_HALF_SPAN_M,
            );
            if walls.iter().any(|f| f.contains(at)) {
                WALL_COLOR
            } else if floors.iter().any(|f| f.contains(at)) {
                FLOOR_COLOR
            } else {
                VOID_COLOR
            }
        })
        .collect()
}

fn map_image(data: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: TEXTURE_PX,
            height: TEXTURE_PX,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    )
}

/// Redraws the map image when needed and slides it under the viewport.
#[allow(clippy::too_many_arguments)]
pub(super) fn update_minimap_image(
    mut commands: Commands,
    session: Res<GameSession>,
    campaign: Option<Res<ActiveCampaign>>,
    terrain: Option<Res<ActiveTerrainState>>,
    images: Option<ResMut<Assets<Image>>>,
    pieces: Query<(&Transform, Option<&Occluder>), With<WfcPieceEntity>>,
    mut state: ResMut<MinimapState>,
    mut nodes: Query<(Entity, &mut Node), With<MinimapImage>>,
) {
    let Some((lead, lead_y)) = lead_ground_position(&session) else {
        return;
    };
    let Ok((image_entity, mut node)) = nodes.single_mut() else {
        return;
    };

    let area = campaign.as_ref().and_then(|c| c.loaded_area_id.clone());
    let dungeon = campaign
        .as_ref()
        .and_then(|c| c.database.area(area.as_ref()?))
        .and_then(|a| match &a.generator {
            AreaGenerator::DungeonWfc(cfg) => Some((cfg.tile_size_m, cfg.level_height_m)),
            AreaGenerator::Outdoor(_) => None,
        });
    let (tile_m, level_m) = dungeon.unwrap_or((DEFAULT_TILE_M, DEFAULT_LEVEL_M));
    let sampler = terrain.as_ref().and_then(|t| t.sampler.clone());
    let key = SourceKey {
        area,
        sampler: sampler.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize),
        pieces: pieces.iter().len(),
        // Dungeon floors are stacked `level_m` apart; only the lead's is drawn.
        level: if sampler.is_some() {
            0
        } else {
            ((lead_y + 1.0) / level_m.max(0.1)).floor() as i32
        },
    };

    if state.source.as_ref() != Some(&key)
        || state.image_center.distance(lead) > REGENERATE_DISTANCE_M
    {
        // Without image assets (headless) only the bookkeeping is maintained.
        if let Some(mut images) = images {
            let data = match &sampler {
                Some(sampler) => outdoor_pixels(sampler, lead),
                None => {
                    let mut floors = Vec::new();
                    let mut walls = Vec::new();
                    for (transform, occluder) in &pieces {
                        let height = transform.translation.y - key.level as f32 * level_m;
                        if height.abs() > level_m * 0.5 {
                            continue;
                        }
                        let center = Vec2::new(transform.translation.x, transform.translation.z);
                        let yaw_rad = transform.rotation.to_euler(EulerRot::YXZ).0;
                        floors.push(Footprint {
                            center,
                            yaw_rad,
                            half_extents: Vec2::splat(tile_m * 0.5),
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
                    indoor_pixels(&floors, &walls, lead)
                }
            };
            commands
                .entity(image_entity)
                .insert(ImageNode::new(images.add(map_image(data))));
            node.display = Display::Flex;
        }
        state.source = Some(key);
        state.image_center = lead;
        state.generation += 1;
    }

    let center = world_to_minimap(state.image_center, lead, PIXELS_PER_METER, PANEL_PX);
    let corner = center - Vec2::splat(IMAGE_HALF_SPAN_M * PIXELS_PER_METER);
    let (left, top) = (Val::Px(corner.x), Val::Px(corner.y));
    if node.left != left || node.top != top {
        node.left = left;
        node.top = top;
    }
}

fn spawn_marker(
    commands: &mut Commands,
    viewport: Entity,
    style: MarkerStyle,
    corner: Vec2,
    turned: Rot2,
) -> Entity {
    let size = style.size_px();
    let marker = commands
        .spawn((
            ChildOf(viewport),
            style,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(corner.x),
                top: Val::Px(corner.y),
                width: Val::Px(size),
                height: Val::Px(size),
                border_radius: BorderRadius::all(Val::Percent(50.0)),
                ..default()
            },
            BackgroundColor(style.color()),
            UiTransform::from_rotation(turned),
            ZIndex(match style {
                MarkerStyle::Lead => 2,
                MarkerStyle::Companion => 1,
                MarkerStyle::Interactable(_) => 0,
            }),
        ))
        .id();
    if style == MarkerStyle::Lead {
        // Facing pointer above the dot; the parent's rotation turns it.
        commands.spawn((
            ChildOf(marker),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(size * 0.5 - 2.0),
                top: Val::Px(-6.0),
                width: Val::Px(4.0),
                height: Val::Px(7.0),
                ..default()
            },
            BackgroundColor(style.color()),
        ));
    }
    marker
}

/// Places party and interactable markers around the Lead Character.
pub(super) fn update_minimap_markers(
    mut commands: Commands,
    session: Res<GameSession>,
    interactables: Query<(&InteractableEntity, &Transform)>,
    viewports: Query<Entity, With<MinimapViewport>>,
    mut markers: Query<(&mut Node, &mut UiTransform), With<MarkerStyle>>,
    mut state: ResMut<MinimapState>,
) {
    let Ok(viewport) = viewports.single() else {
        return;
    };
    let mut wanted: Vec<((EntityUid, MarkerStyle), Vec2, f32)> = Vec::new();
    if let (Some(party), Some((lead, _))) = (session.0.party(), lead_ground_position(&session)) {
        for member in party.members() {
            let style = if member.uid == party.lead_member_uid() {
                MarkerStyle::Lead
            } else {
                MarkerStyle::Companion
            };
            let at = Vec2::new(member.position.x(), member.position.z());
            let projected = world_to_minimap(at, lead, PIXELS_PER_METER, PANEL_PX);
            let (inside, _) = clamp_to_panel(projected, PANEL_PX, style.size_px() * 0.5);
            let rotation = if style == MarkerStyle::Lead {
                arrow_rotation(member.yaw_rad)
            } else {
                0.0
            };
            wanted.push(((member.uid, style), inside, rotation));
        }
        for (interactable, transform) in &interactables {
            let style = MarkerStyle::Interactable(interactable.kind);
            let at = Vec2::new(transform.translation.x, transform.translation.z);
            let projected = world_to_minimap(at, lead, PIXELS_PER_METER, PANEL_PX);
            if !clamp_to_panel(projected, PANEL_PX, 0.0).1 {
                wanted.push(((interactable.uid, style), projected, 0.0));
            }
        }
    }

    let mut previous = std::mem::take(&mut state.markers);
    for (key, position, rotation) in wanted {
        let corner = position - Vec2::splat(key.1.size_px() * 0.5);
        let turned = Rot2::radians(rotation);
        let entity = match previous.remove(&key) {
            Some(entity) => {
                if let Ok((mut node, mut transform)) = markers.get_mut(entity) {
                    let (left, top) = (Val::Px(corner.x), Val::Px(corner.y));
                    if node.left != left || node.top != top {
                        node.left = left;
                        node.top = top;
                    }
                    if transform.rotation != turned {
                        transform.rotation = turned;
                    }
                }
                entity
            }
            None => spawn_marker(&mut commands, viewport, key.1, corner, turned),
        };
        state.markers.insert(key, entity);
    }
    for stale in previous.into_values() {
        commands.entity(stale).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_indoor_pixels_draws_void_floor_and_wall() {
        let floor = Footprint {
            center: Vec2::ZERO,
            yaw_rad: 0.0,
            half_extents: Vec2::splat(10.0),
        };
        let wall = Footprint {
            half_extents: Vec2::splat(2.0),
            ..floor
        };
        let data = indoor_pixels(&[floor], &[wall], Vec2::ZERO);
        let side = TEXTURE_PX as usize;
        let texel = |x: usize, y: usize| &data[(y * side + x) * 4..(y * side + x) * 4 + 4];
        assert_eq!(data.len(), side * side * 4);
        assert_eq!(texel(0, 0), VOID_COLOR);
        assert_eq!(texel(side / 2, side / 2), WALL_COLOR);
        assert_eq!(texel(side / 2 + 8, side / 2), FLOOR_COLOR);
    }
}
