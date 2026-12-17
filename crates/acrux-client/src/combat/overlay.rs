// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Movement preview, path ribbon, threat rings, and spell templates.

use super::decal::{aoe_outline, band_vertices, project_onto_ground, ring_points};
use super::ribbon::{DANGER_COLOR, distance_label, opportunity_marker, ribbon_style};
use super::spline::catmull_rom;
use super::{CombatPreview, CombatView, Targeting};
use crate::input::{PointerProbe, PointerTarget};
use crate::navigation::HostWorld;
use crate::session::{ClientSettings, GameSession, MainCamera, UiPointerState};
use acrux_domain::magic::SpellTarget;
use acrux_domain::tactics::STANDARD_REACH_M;
use acrux_domain::types::WorldPos;
use bevy::asset::RenderAssetUsages;
use bevy::ecs::system::SystemParam;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

const SPLINE_SAMPLES: usize = 6;
const PREVIEW_MOVE_EPSILON_M: f32 = 0.25;
const RING_SEGMENTS: usize = 40;
const THREAT_COLOR: Color = Color::srgba(0.92, 0.25, 0.22, 0.85);
const ALLY_RING_COLOR: Color = Color::srgba(0.35, 0.55, 0.95, 0.35);
const ALLY_TARGET_RING_COLOR: Color = Color::srgba(0.30, 0.92, 0.45, 0.85);
const ALLY_TARGET_RING_RADIUS_M: f32 = 0.65;
const TEMPLATE_COLOR: Color = Color::srgb(1.0, 0.55, 0.15);
const RANGE_COLOR: Color = Color::srgba(0.45, 0.85, 0.95, 0.6);
const RING_WIDTH_M: f32 = 0.08;
const RIBBON_WIDTH_M: f32 = 0.28;

/// Marker on the distance label that follows the ribbon end.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct PreviewLabel;

fn rgb(color: [f32; 3]) -> Color {
    Color::srgb(color[0], color[1], color[2])
}

fn to_vec(p: WorldPos) -> Vec3 {
    Vec3::from_array(p.to_array())
}

/// Recomputes the move preview when the cursor, or the turn, changes.
pub(super) fn update_preview(
    view: Res<CombatView>,
    targeting: Res<Targeting>,
    probe: Res<PointerProbe>,
    ui: Res<UiPointerState>,
    session: Res<GameSession>,
    host: HostWorld,
    mut preview: ResMut<CombatPreview>,
) {
    let (true, Targeting::None, false) = (view.is_party_turn(), &*targeting, ui.over_ui) else {
        *preview = CombatPreview::default();
        return;
    };
    let (PointerTarget::Ground(point), Some(uid)) = (probe.0, view.current) else {
        *preview = CombatPreview::default();
        return;
    };
    let remaining = view.bars.get(&uid).map_or(0.0, |b| b.movement_remaining_m);
    let unchanged = preview
        .target
        .is_some_and(|t| t.distance(point) < PREVIEW_MOVE_EPSILON_M)
        && (preview.remaining_m - remaining).abs() < 1e-3;
    if unchanged {
        return;
    }
    let result = host.with_world(|world| {
        session
            .0
            .preview_move(world, uid, WorldPos::from_xyz(point.x, point.y, point.z))
    });
    *preview = CombatPreview {
        target: Some(point),
        remaining_m: remaining,
        preview: result.ok(),
    };
}

pub(super) fn update_preview_label(
    mut commands: Commands,
    preview: Res<CombatPreview>,
    settings: Res<ClientSettings>,
    cameras: Query<(&Camera, &GlobalTransform), With<MainCamera>>,
    mut labels: Query<(&mut Node, &mut Text), With<PreviewLabel>>,
) {
    if labels.is_empty() {
        commands.spawn((
            PreviewLabel,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                ..default()
            },
            bevy::picking::Pickable::IGNORE,
            Text::new(""),
            TextFont {
                font_size: bevy::text::FontSize::Px(14.0),
                ..default()
            },
            TextColor(Color::srgb(0.95, 0.95, 0.9)),
        ));
        return;
    }
    let screen = preview
        .preview
        .as_ref()
        .and_then(|p| p.path.last().map(|end| (p, *end)))
        .and_then(|(p, end)| {
            let (camera, transform) = cameras.single().ok()?;
            let at = to_vec(end) + Vec3::Y * 0.4;
            let point = camera.world_to_viewport(transform, at).ok()?;
            Some((p, point))
        });
    for (mut node, mut text) in &mut labels {
        match screen {
            Some((p, point)) => {
                node.display = Display::Flex;
                node.left = Val::Px(point.x + 10.0);
                node.top = Val::Px(point.y - 22.0);
                let label = distance_label(
                    settings.0.display_unit,
                    p.cost_m,
                    p.needs_dash,
                    p.opportunity_attackers.len(),
                );
                if text.0 != label {
                    text.0 = label;
                }
            }
            None => node.display = Display::None,
        }
    }
}

/// One draped line to be drawn as a flat band.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Band {
    points: Vec<Vec3>,
    color: Color,
    width_m: f32,
}

/// The bands on screen and the meshes showing them.
#[derive(Default)]
pub(super) struct BandCache {
    bands: Vec<Band>,
    entities: Vec<Entity>,
}

/// Mesh and material stores, absent in apps that do not render.
#[derive(SystemParam)]
pub(super) struct BandAssets<'w> {
    meshes: Option<ResMut<'w, Assets<Mesh>>>,
    materials: Option<ResMut<'w, Assets<StandardMaterial>>>,
}

/// Replaces the band meshes when what should be shown has changed.
fn show_bands(
    commands: &mut Commands,
    assets: &mut BandAssets,
    cache: &mut BandCache,
    bands: Vec<Band>,
) {
    if cache.bands == bands {
        return;
    }
    let (Some(meshes), Some(materials)) = (assets.meshes.as_mut(), assets.materials.as_mut())
    else {
        return;
    };
    for entity in cache.entities.drain(..) {
        commands.entity(entity).try_despawn();
    }
    for band in &bands {
        let (positions, indices) = band_vertices(&band.points, band.width_m);
        let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_indices(Indices::U32(indices));
        let material = StandardMaterial {
            base_color: band.color,
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            ..default()
        };
        let spawned = commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(material)),
            bevy::picking::Pickable::IGNORE,
        ));
        cache.entities.push(spawned.id());
    }
    cache.bands = bands;
}

/// Draws threat rings, the path ribbon with Opportunity Attack markers, and
/// the spell template or range under the cursor.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_overlays(
    mut gizmos: Gizmos,
    mut commands: Commands,
    mut assets: BandAssets,
    mut cache: Local<BandCache>,
    view: Res<CombatView>,
    session: Res<GameSession>,
    preview: Res<CombatPreview>,
    targeting: Res<Targeting>,
    probe: Res<PointerProbe>,
    host: HostWorld,
) {
    if !view.active {
        show_bands(&mut commands, &mut assets, &mut cache, Vec::new());
        return;
    }
    let mut bands = Vec::new();
    let rings = session.0.threat_rings();
    host.with_world(|world| {
        let drape = |points: &[Vec3]| {
            let from_y = points.first().map_or(0.0, |p| p.y);
            project_onto_ground(points, |x, z| {
                world.ground_height(x, z, from_y + 1.0).unwrap_or(from_y)
            })
        };
        for (uid, reach) in &rings {
            let (Some(at), true) = (session.0.combatant_position(*uid), *reach > 0.0) else {
                continue;
            };
            let party = view.order.iter().any(|e| e.uid == *uid && e.is_party);
            let ring = drape(&ring_points(to_vec(at), *reach, RING_SEGMENTS));
            bands.push(Band {
                points: ring,
                color: if party { ALLY_RING_COLOR } else { THREAT_COLOR },
                width_m: RING_WIDTH_M,
            });
        }
        if let Some(found) = &preview.preview
            && found.path.len() >= 2
        {
            let style = ribbon_style(found.needs_dash, found.reaches_target);
            let control: Vec<Vec3> = found.path.iter().map(|p| to_vec(*p)).collect();
            let smooth = drape(&catmull_rom(&control, SPLINE_SAMPLES));
            bands.push(Band {
                points: smooth.clone(),
                color: rgb(style.color),
                width_m: RIBBON_WIDTH_M,
            });
            if let Some(end) = smooth.last() {
                let color = if style.truncated {
                    rgb(DANGER_COLOR)
                } else {
                    rgb(style.color)
                };
                gizmos.circle(
                    Isometry3d::new(*end, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
                    0.3,
                    color,
                );
            }
            for attacker in &found.opportunity_attackers {
                let Some(at) = session.0.combatant_position(*attacker) else {
                    continue;
                };
                let reach = rings
                    .iter()
                    .find(|(u, _)| u == attacker)
                    .map_or(1.5, |(_, r)| *r);
                let marker = opportunity_marker(&smooth, to_vec(at), reach)
                    .or_else(|| smooth.first().copied());
                if let Some(point) = marker {
                    let flat = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
                    gizmos.circle(
                        Isometry3d::new(point + Vec3::Y * 0.1, flat),
                        0.4,
                        rgb(DANGER_COLOR),
                    );
                    gizmos.line(
                        point + Vec3::new(-0.3, 0.1, -0.3),
                        point + Vec3::new(0.3, 0.1, 0.3),
                        rgb(DANGER_COLOR),
                    );
                    gizmos.line(
                        point + Vec3::new(-0.3, 0.1, 0.3),
                        point + Vec3::new(0.3, 0.1, -0.3),
                        rgb(DANGER_COLOR),
                    );
                }
            }
        }
        if let (
            Targeting::Spell {
                target,
                shape,
                range_m,
                ..
            },
            Some(caster),
        ) = (&*targeting, view.current)
            && let Some(origin_pos) = session.0.combatant_position(caster)
        {
            let origin = to_vec(origin_pos);
            if *range_m > 0.0 {
                bands.push(Band {
                    points: drape(&ring_points(origin, *range_m, RING_SEGMENTS * 2)),
                    color: RANGE_COLOR,
                    width_m: RING_WIDTH_M,
                });
            }
            if targeting.targets_ally() {
                let reach = if *range_m > 0.0 {
                    *range_m
                } else {
                    STANDARD_REACH_M
                };
                for entry in &view.order {
                    if !entry.is_party
                        || entry.out
                        || !targeting.accepts_party_member(caster, entry.uid)
                    {
                        continue;
                    }
                    let Some(pos) = session.0.combatant_position(entry.uid) else {
                        continue;
                    };
                    if *target == SpellTarget::Ally && origin_pos.distance(pos) > reach + 0.5 {
                        continue;
                    }
                    bands.push(Band {
                        points: drape(&ring_points(
                            to_vec(pos),
                            ALLY_TARGET_RING_RADIUS_M,
                            RING_SEGMENTS,
                        )),
                        color: ALLY_TARGET_RING_COLOR,
                        width_m: RING_WIDTH_M * 1.5,
                    });
                }
            }
            let aim = match probe.0 {
                PointerTarget::Ground(p) => Some(p),
                _ => None,
            };
            if let (Some(shape), Some(aim)) = (*shape, aim) {
                for outline in aoe_outline(shape, origin, aim) {
                    bands.push(Band {
                        points: drape(&outline),
                        color: TEMPLATE_COLOR,
                        width_m: RING_WIDTH_M * 2.0,
                    });
                }
            }
        }
    });
    show_bands(&mut commands, &mut assets, &mut cache, bands);
}
