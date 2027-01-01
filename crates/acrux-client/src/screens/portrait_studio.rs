// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Offscreen 3D portrait studio for rendering the active character's live game
//! model and equipped gear onto the Character Sheet.

use super::routing::Screen;
use super::state::ScreenState;
use crate::gltf_avatar::{AvatarAnimationState, AvatarEquipment, ModelDatabaseResource};
use crate::procedural_models::{ModelVisualParams, attach_actor_visual, stable_variant_seed};
use crate::session::GameSession;
use acrux_domain::models::EquipmentSocket;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_terrain::ProcLod;
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy_egui::egui;
use std::collections::BTreeMap;

/// Isolated render layer reserved for the offscreen portrait studio.
pub const PORTRAIT_STUDIO_LAYER: usize = 31;

/// Width in pixels of the offscreen portrait render target.
pub const PORTRAIT_STUDIO_WIDTH: u32 = 384;

/// Height in pixels of the offscreen portrait render target.
pub const PORTRAIT_STUDIO_HEIGHT: u32 = 512;

/// World origin of the offscreen studio, far beneath gameplay geometry.
pub const PORTRAIT_STUDIO_ORIGIN: Vec3 = Vec3::new(0.0, -500.0, 0.0);

/// Render order of the studio camera (runs before main cameras).
pub const PORTRAIT_CAMERA_ORDER: isize = -10;

/// Default three-quarter hero yaw in radians.
pub const DEFAULT_PORTRAIT_YAW_RAD: f32 = 0.25;

/// Marker component on the offscreen portrait studio camera.
#[derive(Component)]
pub(super) struct PortraitStudioCamera;

/// Marker component on the offscreen portrait mannequin root.
#[derive(Component)]
pub(super) struct PortraitStudioMannequin;

/// Resource holding the offscreen 3D portrait render target and mannequin state.
#[derive(Resource)]
pub struct PortraitStudioState {
    /// Offscreen RGBA/BGRA render target handle.
    pub image_handle: Handle<Image>,
    /// Registered `egui` texture id for the offscreen render target.
    pub egui_texture_id: Option<egui::TextureId>,
    /// Currently displayed party member UID.
    pub displayed_member: Option<EntityUid>,
    /// Currently displayed model identifier.
    pub displayed_model_id: Option<ContentId>,
    /// Currently displayed visible equipment keyed by socket.
    pub displayed_equipment: BTreeMap<String, ContentId>,
    /// Interactive turntable yaw in radians.
    pub yaw_rad: f32,
    /// Offscreen camera entity.
    pub camera_entity: Option<Entity>,
    /// Spawned mannequin root entity.
    pub mannequin_entity: Option<Entity>,
}

/// Computes the studio camera transform facing `origin + Vec3::Y * target_height`
/// at `distance` meters along the given `yaw_rad`.
#[must_use]
pub fn studio_camera_transform(
    origin: Vec3,
    yaw_rad: f32,
    target_height: f32,
    distance: f32,
) -> Transform {
    let target = origin + Vec3::Y * target_height;
    let offset = Vec3::new(yaw_rad.sin() * distance, 0.12, yaw_rad.cos() * distance);
    Transform::from_translation(target + offset).looking_at(target, Vec3::Y)
}

/// Returns `true` when the studio mannequin must be rebuilt because the active
/// member, model identifier, or visible equipment changed.
#[must_use]
pub fn mannequin_needs_rebuild(
    state: &PortraitStudioState,
    member: EntityUid,
    model_id: &ContentId,
    visible_equipment: &BTreeMap<String, ContentId>,
) -> bool {
    state.mannequin_entity.is_none()
        || state.displayed_member != Some(member)
        || state.displayed_model_id.as_ref() != Some(model_id)
        || state.displayed_equipment != *visible_equipment
}

/// Creates the offscreen render target, isolated studio camera, and lights.
/// Skips GPU setup cleanly in headless test apps without `Assets<Image>`.
pub(super) fn setup_portrait_studio(mut commands: Commands, images: Option<ResMut<Assets<Image>>>) {
    let Some(mut images) = images else {
        return;
    };

    let mut image = Image::new_fill(
        Extent3d {
            width: PORTRAIT_STUDIO_WIDTH,
            height: PORTRAIT_STUDIO_HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Bgra8UnormSrgb,
        default(),
    );
    image.texture_descriptor.usage =
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    let image_handle = images.add(image);

    let layer = RenderLayers::layer(PORTRAIT_STUDIO_LAYER);
    let camera_entity = commands
        .spawn((
            PortraitStudioCamera,
            Camera3d::default(),
            Camera {
                order: PORTRAIT_CAMERA_ORDER,
                is_active: false,
                clear_color: ClearColorConfig::Custom(Color::srgba(0.08, 0.09, 0.12, 1.0)),
                ..default()
            },
            RenderTarget::Image(image_handle.clone().into()),
            studio_camera_transform(PORTRAIT_STUDIO_ORIGIN, 0.0, 0.95, 2.8),
            layer.clone(),
        ))
        .id();

    commands.spawn((
        DirectionalLight {
            illuminance: 14_000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(1.5, 2.5, 2.5).looking_at(Vec3::ZERO, Vec3::Y),
        layer.clone(),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 6_000.0,
            color: Color::srgb(0.75, 0.85, 1.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(-2.0, 1.8, -1.8).looking_at(Vec3::ZERO, Vec3::Y),
        layer,
    ));

    commands.insert_resource(PortraitStudioState {
        image_handle,
        egui_texture_id: None,
        displayed_member: None,
        displayed_model_id: None,
        displayed_equipment: BTreeMap::new(),
        yaw_rad: DEFAULT_PORTRAIT_YAW_RAD,
        camera_entity: Some(camera_entity),
        mannequin_entity: None,
    });
}

/// Synchronizes the offscreen studio camera and mannequin with the open
/// Character Sheet and active member's equipment.
#[allow(clippy::too_many_arguments)]
pub(super) fn sync_portrait_studio(
    mut commands: Commands,
    screen_state: Res<ScreenState>,
    session: Res<GameSession>,
    model_db: Option<Res<ModelDatabaseResource>>,
    studio: Option<ResMut<PortraitStudioState>>,
    mut cameras: Query<&mut Camera, With<PortraitStudioCamera>>,
    mut transforms: Query<&mut Transform, With<PortraitStudioMannequin>>,
    mut visuals: ModelVisualParams<'_>,
) {
    let Some(mut studio) = studio else {
        return;
    };

    let open = screen_state.stack.screens().contains(&Screen::Inventory);
    for mut cam in &mut cameras {
        cam.is_active = open;
    }
    if !open {
        return;
    }

    studio.yaw_rad = screen_state.portrait_yaw_rad;
    let Some(party) = session.0.party() else {
        return;
    };
    let member_uid = screen_state.acting_member(party);
    let Some(member) = party.member(member_uid) else {
        return;
    };
    let Some(model_db) = model_db else {
        return;
    };

    let visible_equipment =
        member.visible_equipment_with_stance(&session.0.rules().items, session.0.combat_active());
    if mannequin_needs_rebuild(&studio, member_uid, &member.model_id, &visible_equipment) {
        if let Some(old) = studio.mannequin_entity.take() {
            commands.entity(old).try_despawn();
        }
        if let Some(model_def) = model_db.0.get(&member.model_id) {
            let equipped: BTreeMap<EquipmentSocket, ContentId> = visible_equipment
                .iter()
                .map(|(k, v)| (EquipmentSocket::from_key(k), v.clone()))
                .collect();
            let root = commands
                .spawn((
                    PortraitStudioMannequin,
                    Name::new(format!("portrait_studio_{}", member.id)),
                    Transform::from_translation(PORTRAIT_STUDIO_ORIGIN)
                        .with_rotation(Quat::from_rotation_y(studio.yaw_rad)),
                    Visibility::default(),
                    AvatarAnimationState::default(),
                    AvatarEquipment {
                        equipped,
                        attached_entities: BTreeMap::new(),
                    },
                    RenderLayers::layer(PORTRAIT_STUDIO_LAYER),
                ))
                .id();
            let slot = party
                .members()
                .iter()
                .position(|m| m.uid == member_uid)
                .unwrap_or(0);
            let variant_seed = stable_variant_seed(member.id.as_str(), slot as u64);
            attach_actor_visual(
                &mut commands,
                root,
                model_def,
                variant_seed,
                ProcLod::Lod0,
                &mut visuals,
            );
            studio.mannequin_entity = Some(root);
        }
        studio.displayed_member = Some(member_uid);
        studio.displayed_model_id = Some(member.model_id.clone());
        studio.displayed_equipment = visible_equipment;
    }

    if let Some(mannequin) = studio.mannequin_entity
        && let Ok(mut tf) = transforms.get_mut(mannequin)
    {
        tf.rotation = Quat::from_rotation_y(studio.yaw_rad);
    }
}

/// Propagates [`PORTRAIT_STUDIO_LAYER`] to any newly spawned descendant meshes
/// under [`PortraitStudioMannequin`] (e.g. async `.glb` scenes and socket gear).
pub(super) fn propagate_portrait_studio_layer(
    mut commands: Commands,
    mannequins: Query<Entity, With<PortraitStudioMannequin>>,
    children: Query<&Children>,
    layers: Query<&RenderLayers>,
) {
    let target = RenderLayers::layer(PORTRAIT_STUDIO_LAYER);
    let mut stack: Vec<Entity> = mannequins.iter().collect();
    while let Some(entity) = stack.pop() {
        if layers.get(entity).ok() != Some(&target) {
            commands.entity(entity).insert(target.clone());
        }
        if let Ok(kids) = children.get(entity) {
            stack.extend(kids.iter());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state(member: EntityUid, model_id: ContentId) -> PortraitStudioState {
        let mut equipment = BTreeMap::new();
        equipment.insert(
            "hand_r".to_string(),
            ContentId::new("iron_longsword").unwrap_or_else(|_| model_id.clone()),
        );
        PortraitStudioState {
            image_handle: Handle::default(),
            egui_texture_id: None,
            displayed_member: Some(member),
            displayed_model_id: Some(model_id),
            displayed_equipment: equipment,
            yaw_rad: DEFAULT_PORTRAIT_YAW_RAD,
            camera_entity: None,
            mannequin_entity: Some(Entity::PLACEHOLDER),
        }
    }

    #[test]
    fn test_mannequin_needs_rebuild_on_member_model_or_equipment_change()
    -> Result<(), Box<dyn std::error::Error>> {
        let m1 = EntityUid::new();
        let m2 = EntityUid::new();
        let knight = ContentId::new("hero_knight")?;
        let mage = ContentId::new("hero_mage")?;
        let sword = ContentId::new("iron_longsword")?;
        let shield = ContentId::new("kite_shield")?;

        let base_state = sample_state(m1, knight.clone());
        let same_eq = BTreeMap::from([("hand_r".to_string(), sword.clone())]);
        let changed_eq = BTreeMap::from([
            ("hand_r".to_string(), sword),
            ("hand_l".to_string(), shield),
        ]);

        let cases = [
            ("same_all", &base_state, m1, &knight, &same_eq, false),
            ("switched_member", &base_state, m2, &knight, &same_eq, true),
            ("changed_model", &base_state, m1, &mage, &same_eq, true),
            (
                "changed_equipment",
                &base_state,
                m1,
                &knight,
                &changed_eq,
                true,
            ),
        ];

        for (label, state, member, model, eq, expected) in cases {
            assert_eq!(
                mannequin_needs_rebuild(state, member, model, eq),
                expected,
                "case: {label}"
            );
        }
        Ok(())
    }

    #[test]
    fn test_studio_camera_transform_faces_target_at_requested_distance() {
        let origin = Vec3::new(0.0, -500.0, 0.0);
        let tf = studio_camera_transform(origin, 0.0, 0.95, 2.8);
        let target = origin + Vec3::Y * 0.95;
        let horizontal = Vec2::new(tf.translation.x - target.x, tf.translation.z - target.z);
        assert!((horizontal.length() - 2.8).abs() < 1e-4);
        assert!(tf.forward().dot((target - tf.translation).normalize()) > 0.999);
    }
}
