// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! GLTF 2.0 (`.glb`) asset caching, transform normalization, physics colliders,
//! skeletal animation graph playback, and bone-socket equipment attachment.

mod systems;

pub use systems::{
    drive_avatar_animation_transitions, setup_avatar_animation_graphs,
    sync_avatar_equipment_sockets,
};

use crate::foliage_material::TreeSettings;
use crate::procedural_models::ProceduralModelCache;
use crate::wind::BuildingSettings;
use acrux_domain::models::{
    AnimationAction, AnimationClips, ColliderSpec, EquipmentSocket, ModelAssetDef, ModelDatabase,
    ModelSockets,
};
use acrux_domain::types::ContentId;
use avian3d::prelude::Collider;
use bevy::gltf::{Gltf, GltfAssetLabel};
use bevy::prelude::*;
use bevy::world_serialization::{WorldAsset, WorldAssetRoot};
use std::collections::{BTreeMap, HashMap};

/// Bevy [`Resource`] wrapping the campaign's validated [`ModelDatabase`].
#[derive(Resource, Clone, Debug, Default)]
pub struct ModelDatabaseResource(pub ModelDatabase);

/// On-demand cache of loaded GLTF [`WorldAsset`] scene handles and root [`Gltf`] handles.
#[derive(Resource, Default, Debug)]
pub struct GlbHandleCache {
    /// Cached scene handles keyed by `"{glb_path}#Scene{scene_index}"`.
    pub scenes: HashMap<String, Handle<WorldAsset>>,
    /// Cached root [`Gltf`] asset handles keyed by `glb_path`.
    pub gltfs: HashMap<String, Handle<Gltf>>,
}

impl GlbHandleCache {
    /// Formats the canonical cache key for a scene within a `.glb` asset.
    #[must_use]
    pub fn scene_cache_key(glb_path: &str, scene_index: usize) -> String {
        format!("{glb_path}#Scene{scene_index}")
    }

    /// Returns a cached scene handle or initiates loading via [`AssetServer`].
    pub fn load_scene(
        &mut self,
        asset_server: &AssetServer,
        glb_path: &str,
        scene_index: usize,
    ) -> Handle<WorldAsset> {
        let key = Self::scene_cache_key(glb_path, scene_index);
        if let Some(existing) = self.scenes.get(&key) {
            return existing.clone();
        }
        let label_path = GltfAssetLabel::Scene(scene_index).from_asset(glb_path.to_string());
        let handle: Handle<WorldAsset> = asset_server.load(label_path);
        self.scenes.insert(key, handle.clone());
        handle
    }

    /// Returns a cached root [`Gltf`] handle or initiates loading via [`AssetServer`].
    pub fn load_gltf(&mut self, asset_server: &AssetServer, glb_path: &str) -> Handle<Gltf> {
        if let Some(existing) = self.gltfs.get(glb_path) {
            return existing.clone();
        }
        let handle: Handle<Gltf> = asset_server.load(glb_path.to_string());
        self.gltfs.insert(glb_path.to_string(), handle.clone());
        handle
    }
}

/// Marker component placed on child normalization nodes spawned by [`attach_glb_model`].
///
/// Isolates `yaw_offset_deg`, `effective_scale`, and `y_offset` from the parent entity's
/// gameplay transform.
#[derive(Component, Debug, Clone, Copy, Default)]
pub struct GlbModelNode;

/// Computes the child normalization [`Transform`] for a [`ModelAssetDef`], if required.
///
/// Returns `None` when the model needs no yaw, scale, or vertical offset correction.
#[must_use]
pub fn glb_normalization_transform(def: &ModelAssetDef) -> Option<Transform> {
    if !def.needs_normalization_node() {
        return None;
    }
    Some(Transform {
        translation: Vec3::new(0.0, def.y_offset, 0.0),
        rotation: Quat::from_rotation_y(def.yaw_offset_deg.to_radians()),
        scale: Vec3::from_array(def.effective_scale()),
    })
}

/// Attaches a `.glb` scene to `root_entity`, inserting a [`GlbModelNode`] child whenever
/// [`glb_normalization_transform`] returns `Some`.
///
/// Returns the entity carrying [`WorldAssetRoot`] (either the new child node or `root_entity`).
pub fn attach_glb_model(
    commands: &mut Commands,
    root_entity: Entity,
    def: &ModelAssetDef,
    scene_handle: Handle<WorldAsset>,
) -> Entity {
    if let Some(norm_transform) = glb_normalization_transform(def) {
        commands
            .spawn((
                GlbModelNode,
                norm_transform,
                WorldAssetRoot(scene_handle),
                ChildOf(root_entity),
            ))
            .id()
    } else {
        commands
            .entity(root_entity)
            .insert(WorldAssetRoot(scene_handle));
        root_entity
    }
}

/// Local half extents of a [`ColliderSpec`]'s bounds, if it has a primitive shape.
///
/// # Examples
///
/// ```
/// use acrux_client::gltf_avatar::spec_half_extents;
/// use acrux_domain::models::ColliderSpec;
/// use bevy::prelude::Vec3;
///
/// let spec = ColliderSpec::Capsule { radius: 0.35, height: 1.1 };
/// assert_eq!(spec_half_extents(&spec), Some(Vec3::new(0.35, 0.9, 0.35)));
/// ```
#[must_use]
pub fn spec_half_extents(spec: &ColliderSpec) -> Option<Vec3> {
    if !spec.has_valid_dimensions() {
        return None;
    }
    match *spec {
        ColliderSpec::None | ColliderSpec::Trimesh => None,
        ColliderSpec::Capsule { radius, height } => {
            Some(Vec3::new(radius, height * 0.5 + radius, radius))
        }
        ColliderSpec::Cuboid { half_extents } => Some(Vec3::from_array(half_extents)),
        ColliderSpec::Cylinder { radius, height } => Some(Vec3::new(radius, height * 0.5, radius)),
        ColliderSpec::Sphere { radius } => Some(Vec3::splat(radius)),
    }
}

/// Converts a domain [`ColliderSpec`] into an [`avian3d::prelude::Collider`], if representable.
///
/// Models rest on their origin, so the shape is raised to span `0..height`.
///
/// Returns `None` for [`ColliderSpec::None`], [`ColliderSpec::Trimesh`], or invalid dimensions.
#[must_use]
pub fn collider_from_spec(spec: &ColliderSpec) -> Option<Collider> {
    let center = Vec3::new(0.0, spec_half_extents(spec)?.y, 0.0);
    let shape = match *spec {
        ColliderSpec::None | ColliderSpec::Trimesh => return None,
        ColliderSpec::Capsule { radius, height } => Collider::capsule(radius, height),
        ColliderSpec::Cuboid { half_extents } => Collider::cuboid(
            half_extents[0] * 2.0,
            half_extents[1] * 2.0,
            half_extents[2] * 2.0,
        ),
        ColliderSpec::Cylinder { radius, height } => Collider::cylinder(radius, height),
        ColliderSpec::Sphere { radius } => Collider::sphere(radius),
    };
    Some(Collider::compound(vec![(center, Quat::IDENTITY, shape)]))
}

/// Skeletal animation and bone socket metadata attached to a spawned `.glb` character root.
#[derive(Component, Debug, Clone)]
pub struct AvatarRig {
    /// Content identifier of the character model in [`ModelDatabase`].
    pub model_id: ContentId,
    /// Root [`Gltf`] handle used to inspect `named_animations` once loaded.
    pub gltf_handle: Handle<Gltf>,
    /// Authored mapping from logical [`AnimationAction`] to GLTF clip names.
    pub clips: AnimationClips,
    /// Authored mapping from logical [`EquipmentSocket`] to GLTF skeleton bone names.
    pub sockets: ModelSockets,
    /// Whether the Bevy [`AnimationGraph`] has been constructed for this rig.
    pub graph_built: bool,
    /// Map from [`AnimationAction`] to its node index in the built [`AnimationGraph`].
    pub node_indices: HashMap<AnimationAction, AnimationNodeIndex>,
}

impl AvatarRig {
    /// Creates an unbuilt [`AvatarRig`] from a [`ModelAssetDef`] and root [`Gltf`] handle.
    #[must_use]
    pub fn from_def(def: &ModelAssetDef, gltf_handle: Handle<Gltf>) -> Self {
        Self {
            model_id: def.id.clone(),
            gltf_handle,
            clips: def.animations.clone(),
            sockets: def.sockets.clone(),
            graph_built: false,
            node_indices: HashMap::new(),
        }
    }

    /// Creates an [`AvatarRig`] for a procedural actor skeleton whose bones are
    /// spawned locally and driven by [`crate::actor_animator::BoundActorSkeleton`].
    #[must_use]
    pub fn from_procedural(def: &ModelAssetDef, sockets: ModelSockets) -> Self {
        Self {
            model_id: def.id.clone(),
            gltf_handle: Handle::default(),
            clips: AnimationClips::default(),
            sockets,
            graph_built: true,
            node_indices: HashMap::new(),
        }
    }
}

/// Runtime skeletal animation playback request and state for an avatar entity.
#[derive(Component, Debug, Clone)]
pub struct AvatarAnimationState {
    /// Desired animation action to transition into.
    pub desired: AnimationAction,
    /// Currently active animation action once playback has started.
    pub active: Option<AnimationAction>,
    /// Cross-fade blend duration in seconds.
    pub blend_secs: f32,
    /// Whether the active animation should loop continuously.
    pub looping: bool,
    /// Playback speed multiplier, so feet match the ground speed.
    pub playback_rate: f32,
}

impl Default for AvatarAnimationState {
    fn default() -> Self {
        Self {
            desired: AnimationAction::Idle,
            active: None,
            blend_secs: 0.2,
            looping: true,
            playback_rate: 1.0,
        }
    }
}

impl AvatarAnimationState {
    /// Returns `true` for standard continuous locomotion/idle actions that loop by default.
    #[must_use]
    pub const fn is_looping_action(action: AnimationAction) -> bool {
        matches!(
            action,
            AnimationAction::Idle
                | AnimationAction::Walk
                | AnimationAction::Run
                | AnimationAction::CombatIdle
        )
    }

    /// Updates `desired` and sets `looping` according to [`Self::is_looping_action`].
    pub fn request(&mut self, action: AnimationAction, blend_secs: f32) {
        self.desired = action;
        self.blend_secs = blend_secs.max(0.0);
        self.looping = Self::is_looping_action(action);
    }
}

/// Component tracking equipped `.glb` item models and their spawned socket child entities.
#[derive(Component, Debug, Clone, Default)]
pub struct AvatarEquipment {
    /// Desired equipment model IDs keyed by logical [`EquipmentSocket`].
    pub equipped: BTreeMap<EquipmentSocket, ContentId>,
    /// Currently spawned attachment child entities keyed by [`EquipmentSocket`].
    pub attached_entities: BTreeMap<EquipmentSocket, Entity>,
}

/// Marker component placed on equipment attachment child entities parented to skeleton bones.
#[derive(Component, Debug, Clone)]
pub struct SocketAttachment {
    /// Logical socket this attachment occupies.
    pub socket: EquipmentSocket,
    /// Model identifier currently mounted on this socket.
    pub model_id: ContentId,
}

/// Plugin registering GLTF handle caching, skeletal animation playback, and equipment sockets.
///
/// Safe under headless [`MinimalPlugins`] tests.
pub struct GltfAvatarPlugin;

impl Plugin for GltfAvatarPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ModelDatabaseResource>();
        app.init_resource::<GlbHandleCache>();
        app.init_resource::<ProceduralModelCache>();
        app.init_resource::<TreeSettings>();
        app.init_resource::<BuildingSettings>();
        app.add_systems(
            Update,
            (
                setup_avatar_animation_graphs,
                drive_avatar_animation_transitions,
                sync_avatar_equipment_sockets,
            )
                .chain(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::platform::collections::HashMap as BevyHashMap;

    fn sample_model_def(slug: &str, yaw_deg: f32, y_offset: f32, scale: f32) -> ModelAssetDef {
        let Ok(id) = ContentId::new(slug) else {
            panic!("slug '{slug}' must be valid");
        };
        ModelAssetDef {
            id,
            glb_path: format!("assets/models/{slug}.glb"),
            ahmt_path: String::new(),
            procedural: None,
            scene_index: 0,
            scale,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset,
            yaw_offset_deg: yaw_deg,
            collider: ColliderSpec::Capsule {
                radius: 0.35,
                height: 1.1,
            },
            sockets: ModelSockets {
                hand_r: Some("hand_r".to_string()),
                ..ModelSockets::default()
            },
            animations: AnimationClips {
                idle: Some("idle".to_string()),
                walk: Some("walk".to_string()),
                attack_melee: Some("attack".to_string()),
                ..AnimationClips::default()
            },
        }
    }

    #[test]
    fn test_glb_normalization_transform_identity_and_offset() {
        let identity = sample_model_def("crate_box", 0.0, 0.0, 1.0);
        assert!(glb_normalization_transform(&identity).is_none());

        let adjusted = sample_model_def("hero", 180.0, -0.25, 1.5);
        let Some(tf) = glb_normalization_transform(&adjusted) else {
            panic!("adjusted model must require normalization node");
        };
        assert!((tf.translation.y + 0.25).abs() < 1e-6);
        assert!((tf.scale.x - 1.5).abs() < 1e-6);
        let expected_rot = Quat::from_rotation_y(std::f32::consts::PI);
        assert!(tf.rotation.angle_between(expected_rot) < 1e-4);
    }

    #[test]
    fn test_collider_from_spec_maps_all_primitives() {
        assert!(collider_from_spec(&ColliderSpec::None).is_none());
        assert!(collider_from_spec(&ColliderSpec::Trimesh).is_none());
        assert!(
            collider_from_spec(&ColliderSpec::Capsule {
                radius: 0.35,
                height: 1.2,
            })
            .is_some()
        );
        assert!(
            collider_from_spec(&ColliderSpec::Cuboid {
                half_extents: [0.5, 1.0, 0.5],
            })
            .is_some()
        );
        assert!(
            collider_from_spec(&ColliderSpec::Cylinder {
                radius: 0.4,
                height: 2.5,
            })
            .is_some()
        );
        assert!(collider_from_spec(&ColliderSpec::Sphere { radius: 0.75 }).is_some());
        assert!(collider_from_spec(&ColliderSpec::Sphere { radius: -1.0 }).is_none());
    }

    #[test]
    fn test_avatar_animation_graph_setup_and_transition_headless() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.insert_resource(Assets::<Gltf>::default());
        app.insert_resource(Assets::<AnimationClip>::default());
        app.insert_resource(Assets::<AnimationGraph>::default());
        app.add_plugins(GltfAvatarPlugin);

        let idle_clip = app
            .world_mut()
            .resource_mut::<Assets<AnimationClip>>()
            .add(AnimationClip::default());
        let walk_clip = app
            .world_mut()
            .resource_mut::<Assets<AnimationClip>>()
            .add(AnimationClip::default());

        let mut named_animations = BevyHashMap::default();
        named_animations.insert("idle".into(), idle_clip);
        named_animations.insert("walk".into(), walk_clip);

        let gltf_asset = Gltf {
            scenes: Vec::new(),
            named_scenes: BevyHashMap::default(),
            meshes: Vec::new(),
            named_meshes: BevyHashMap::default(),
            materials: Vec::new(),
            named_materials: BevyHashMap::default(),
            nodes: Vec::new(),
            named_nodes: BevyHashMap::default(),
            skins: Vec::new(),
            named_skins: BevyHashMap::default(),
            default_scene: None,
            animations: Vec::new(),
            named_animations,
            source: None,
        };
        let gltf_handle = app
            .world_mut()
            .resource_mut::<Assets<Gltf>>()
            .add(gltf_asset);

        let hero_def = sample_model_def("hero", 0.0, 0.0, 1.0);
        let avatar_root = app
            .world_mut()
            .spawn((
                AvatarRig::from_def(&hero_def, gltf_handle),
                AvatarAnimationState::default(),
            ))
            .id();
        let player_entity = app
            .world_mut()
            .spawn((AnimationPlayer::default(), ChildOf(avatar_root)))
            .id();

        app.update();

        let Some(rig) = app.world().get::<AvatarRig>(avatar_root) else {
            panic!("AvatarRig must exist");
        };
        assert!(rig.graph_built);
        assert!(rig.node_indices.contains_key(&AnimationAction::Idle));
        assert!(rig.node_indices.contains_key(&AnimationAction::Walk));
        assert!(!rig.node_indices.contains_key(&AnimationAction::AttackMelee));
        assert!(
            app.world()
                .get::<AnimationGraphHandle>(player_entity)
                .is_some()
        );
        assert!(
            app.world()
                .get::<AnimationTransitions>(player_entity)
                .is_some()
        );

        if let Some(mut state) = app.world_mut().get_mut::<AvatarAnimationState>(avatar_root) {
            state.request(AnimationAction::Walk, 0.15);
        }
        app.update();

        let Some(state) = app.world().get::<AvatarAnimationState>(avatar_root) else {
            panic!("AvatarAnimationState must exist");
        };
        assert_eq!(state.active, Some(AnimationAction::Walk));
    }

    #[test]
    fn test_avatar_equipment_socket_attachment_and_removal_headless() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(GltfAvatarPlugin);

        let hero_def = sample_model_def("hero_knight", 0.0, 0.0, 1.0);
        let sword_def = sample_model_def("iron_sword", 90.0, 0.0, 1.0);
        let sword_id = sword_def.id.clone();

        if let Some(mut db) = app.world_mut().get_resource_mut::<ModelDatabaseResource>()
            && let Err(err) = db.0.insert(sword_def)
        {
            panic!("failed inserting sword_def: {err}");
        }

        let mut equipment = AvatarEquipment::default();
        equipment
            .equipped
            .insert(EquipmentSocket::HandR, sword_id.clone());

        let avatar_root = app
            .world_mut()
            .spawn((AvatarRig::from_def(&hero_def, Handle::default()), equipment))
            .id();
        let hand_bone = app
            .world_mut()
            .spawn((Name::new("hand_r"), ChildOf(avatar_root)))
            .id();

        app.update();

        let Some(eq) = app.world().get::<AvatarEquipment>(avatar_root) else {
            panic!("AvatarEquipment must exist");
        };
        let Some(&attached_entity) = eq.attached_entities.get(&EquipmentSocket::HandR) else {
            panic!("iron_sword must attach to hand_r bone");
        };
        let Some(parent) = app.world().get::<ChildOf>(attached_entity) else {
            panic!("attached equipment must be parented to bone");
        };
        assert_eq!(parent.0, hand_bone);

        if let Some(mut eq_mut) = app.world_mut().get_mut::<AvatarEquipment>(avatar_root) {
            eq_mut.equipped.remove(&EquipmentSocket::HandR);
        }
        app.update();

        let Some(eq_after) = app.world().get::<AvatarEquipment>(avatar_root) else {
            panic!("AvatarEquipment must still exist");
        };
        assert!(eq_after.attached_entities.is_empty());
    }
}
