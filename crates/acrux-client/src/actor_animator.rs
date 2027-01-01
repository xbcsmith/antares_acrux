// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Procedural actor bone animation, one-shot playback, and head look-at tracking.

use crate::gltf_avatar::AvatarAnimationState;
use crate::screens::ScreenState;
use acrux_domain::models::AnimationAction;
use acrux_domain::procedural::{ActorMaterialSpec, BodyPlan, ProceduralActorSpec};
use acrux_terrain::procgen::{BodyCoverageMask, evaluate_actor_pose};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use std::collections::BTreeMap;

/// Exponential bone smoothing rate (`1 - exp(-SMOOTH_RATE * dt)`).
const POSE_SMOOTH_RATE: f32 = 14.0;

/// Maximum head look-at yaw angle in degrees (clamped symmetrically).
const MAX_LOOK_YAW_DEG: f32 = 55.0;

/// Maximum head look-at pitch angle in degrees (clamped symmetrically).
const MAX_LOOK_PITCH_DEG: f32 = 25.0;

/// Component binding a procedural actor root entity to its spawned bone hierarchy.
#[derive(Component, Debug, Clone)]
pub struct BoundActorSkeleton {
    /// Body plan passed to [`evaluate_actor_pose`].
    pub body_plan: BodyPlan,
    /// Map from canonical lowercase bone name to `(bone_entity, rest_local_transform)`.
    pub bones: BTreeMap<String, (Entity, Transform)>,
    /// Parent entity owning the spawned bone hierarchy and skinned body meshes.
    pub hierarchy_parent: Entity,
    /// Ordered bone entities aligned 1:1 with `joint_names` and `inverse_bind_poses`.
    pub joint_entities: Vec<Entity>,
    /// Ordered canonical bone names aligned 1:1 with `joint_entities`.
    pub joint_names: Vec<String>,
    /// Inverse bind poses handle shared by the body mesh and any equipped skinned `.ahmt` gear.
    pub inverse_bind_poses: Option<Handle<SkinnedMeshInverseBindposes>>,
    /// Deterministic variant seed used to deform body and fitted `.ahmt` gear identically.
    pub variant_seed: u64,
    /// Ground weathering blend strength mirrored onto equipped `.ahmt` gear.
    pub ground_weathering: f32,
    /// Fallback trim PBR material applied to equipped `.ahmt` gear.
    pub trim_material: ActorMaterialSpec,
    /// Original procedural actor specification used to rebuild masked body meshes.
    pub actor_spec: Option<ProceduralActorSpec>,
    /// Spawned skinned body mesh child entities replaced when [`Self::body_coverage`] changes.
    pub body_mesh_entities: Vec<Entity>,
    /// Active covered-body mask driven by equipped armor, pants, boots, gloves, and belts.
    pub body_coverage: BodyCoverageMask,
    /// Measured `(min, max)` skull bounding box in `"head"` bone local space, used
    /// to fit rigid headgear (helmets, hoods, hats, crowns) without clipping.
    pub head_bounds: Option<(Vec3, Vec3)>,
    /// Normalized phase in `[0.0, 1.0)` for looping actions or `[0.0, 1.0]` for one-shots.
    pub phase: f32,
    /// Most recently evaluated action, used to reset phase on transitions.
    pub last_action: AnimationAction,
    /// Normalized clamped progress in `[0.0, 1.0]` for one-shot actions.
    pub one_shot_t: f32,
}

/// Optional target causing a procedural actor's `"head"` bone to turn toward a world point.
#[derive(Component, Debug, Clone, Copy)]
pub struct ActorLookTarget {
    /// World-space position the actor looks toward.
    pub target_world: Vec3,
}

fn cycle_duration_secs(action: AnimationAction) -> f32 {
    match action {
        AnimationAction::Idle => 2.4,
        AnimationAction::CombatIdle => 1.6,
        AnimationAction::Walk => 0.9,
        AnimationAction::Run => 0.55,
        AnimationAction::Interact => 0.7,
        AnimationAction::AttackMelee => 0.55,
        AnimationAction::AttackRanged => 0.75,
        AnimationAction::Cast => 0.85,
        AnimationAction::Hit => 0.35,
        AnimationAction::Die => 0.8,
    }
}

fn approx_head_height(body_plan: &BodyPlan) -> f32 {
    match body_plan {
        BodyPlan::Biped(b) => b.height_m * (1.0 - 0.5 * b.head_ratio),
        BodyPlan::MultiLegged(q) => q.shoulder_height_m + q.body_radius_m * 0.5,
        BodyPlan::Serpentine(s) => s.body_radius_m * 2.0,
        BodyPlan::Amorphous(a) => a.hover_height_m + a.core_radius_m * a.vertical_squash,
    }
}

fn compute_look_rotation(
    body_plan: &BodyPlan,
    root_global: &GlobalTransform,
    target_world: Vec3,
) -> Quat {
    let local_target = root_global
        .affine()
        .inverse()
        .transform_point3(target_world);
    let eye_local = Vec3::new(0.0, approx_head_height(body_plan), 0.0);
    let dir = local_target - eye_local;
    if dir.length_squared() < 1e-6 {
        return Quat::IDENTITY;
    }
    let max_yaw = MAX_LOOK_YAW_DEG.to_radians();
    let max_pitch = MAX_LOOK_PITCH_DEG.to_radians();
    let yaw = dir.x.atan2(dir.z).clamp(-max_yaw, max_yaw);
    let horiz = dir.x.hypot(dir.z).max(1e-4);
    let pitch = (-dir.y.atan2(horiz)).clamp(-max_pitch, max_pitch);
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch)
}

/// Advances procedural actor animation phases, evaluates bone pose deltas via
/// [`evaluate_actor_pose`], smoothly blends local bone transforms, and applies
/// clamped head look-at tracking when [`ActorLookTarget`] is present.
///
/// Freezes phase progression and bone updates whenever [`ScreenState::time_frozen`]
/// returns `true`.
pub fn animate_procedural_actors(
    time: Res<Time>,
    screens: Option<Res<ScreenState>>,
    mut actors: Query<(
        &mut BoundActorSkeleton,
        &AvatarAnimationState,
        &GlobalTransform,
        Option<&ActorLookTarget>,
    )>,
    mut transforms: Query<&mut Transform>,
) {
    if screens.as_ref().is_some_and(|s| s.time_frozen()) {
        return;
    }

    let dt = time.delta_secs().max(0.0);
    let alpha = 1.0 - (-POSE_SMOOTH_RATE * dt).exp();

    for (mut skel, state, root_global, look_target) in &mut actors {
        let action = state.desired;
        if skel.last_action != action {
            skel.last_action = action;
            skel.phase = 0.0;
            skel.one_shot_t = 0.0;
        }

        let rate = state.playback_rate.max(0.0);
        let step = (dt / cycle_duration_secs(action)) * rate;
        if AvatarAnimationState::is_looping_action(action) {
            skel.phase = (skel.phase + step).rem_euclid(1.0);
        } else {
            skel.one_shot_t = (skel.one_shot_t + step).clamp(0.0, 1.0);
            skel.phase = skel.one_shot_t;
        }

        let pose = evaluate_actor_pose(&skel.body_plan, action, skel.phase, state.playback_rate);
        let head_look_rot = look_target
            .map(|look| compute_look_rotation(&skel.body_plan, root_global, look.target_world));

        for (bone_name, &(bone_entity, rest)) in &skel.bones {
            let (target_t, mut target_r, target_s) = if let Some(delta) = pose.get(bone_name) {
                (
                    rest.translation + delta.translation_offset,
                    rest.rotation * delta.rotation_offset,
                    rest.scale * delta.scale_multiplier,
                )
            } else {
                (rest.translation, rest.rotation, rest.scale)
            };

            if bone_name == "head"
                && let Some(look_rot) = head_look_rot
            {
                target_r *= look_rot;
            }

            if let Ok(mut tf) = transforms.get_mut(bone_entity) {
                tf.translation = tf.translation.lerp(target_t, alpha);
                tf.rotation = tf.rotation.slerp(target_r.normalize(), alpha);
                tf.scale = tf.scale.lerp(target_s, alpha);
            }
        }
    }
}

/// Plugin registering [`animate_procedural_actors`] in the [`Update`] schedule.
///
/// Safe to add in headless [`MinimalPlugins`] applications.
pub struct ActorAnimatorPlugin;

impl Plugin for ActorAnimatorPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, animate_procedural_actors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gltf_avatar::{AvatarEquipment, AvatarRig, GltfAvatarPlugin, ModelDatabaseResource};
    use crate::procedural_models::{ModelVisualParams, ProceduralModelPlugin, attach_actor_visual};
    use crate::screens::Screen;
    use acrux_domain::models::{
        AnimationClips, ColliderSpec, EquipmentSocket, ModelAssetDef, ModelSockets,
    };
    use acrux_domain::procedural::{ProceduralActorSpec, ProceduralModelSpec};
    use acrux_domain::types::ContentId;
    use acrux_terrain::ProcLod;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::gltf::Gltf;
    use bevy::world_serialization::{WorldAsset, WorldAssetRoot};
    use std::time::Duration;

    fn sample_actor_def(id_str: &str, glb_path: &str) -> ModelAssetDef {
        let Ok(id) = ContentId::new(id_str) else {
            panic!("valid actor id");
        };
        ModelAssetDef {
            id,
            glb_path: glb_path.to_string(),
            ahmt_path: String::new(),
            procedural: Some(ProceduralModelSpec::Actor(ProceduralActorSpec::default())),
            scene_index: 0,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset: 0.0,
            yaw_offset_deg: 0.0,
            collider: ColliderSpec::Capsule {
                radius: 0.35,
                height: 1.1,
            },
            sockets: ModelSockets::default(),
            animations: AnimationClips::default(),
        }
    }

    fn snapshot_bone_transforms(app: &App, root: Entity) -> BTreeMap<String, (Vec3, Quat)> {
        let Some(skel) = app.world().get::<BoundActorSkeleton>(root) else {
            panic!("BoundActorSkeleton must exist on procedural actor");
        };
        let mut out = BTreeMap::new();
        for (name, &(entity, _)) in &skel.bones {
            if let Some(tf) = app.world().get::<Transform>(entity) {
                out.insert(name.clone(), (tf.translation, tf.rotation));
            }
        }
        out
    }

    fn any_bone_moved(
        before: &BTreeMap<String, (Vec3, Quat)>,
        after: &BTreeMap<String, (Vec3, Quat)>,
    ) -> bool {
        before.iter().any(|(name, &(bt, br))| {
            after
                .get(name)
                .is_some_and(|&(at, ar)| bt.distance(at) > 1e-4 || br.angle_between(ar) > 1e-4)
        })
    }

    #[test]
    fn test_procedural_actor_equipment_socket_binding_animation_and_pause_freeze() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            TransformPlugin,
            AssetPlugin::default(),
            GltfAvatarPlugin,
            ProceduralModelPlugin,
            ActorAnimatorPlugin,
        ));
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_millis(100),
        ));
        app.init_resource::<ScreenState>();
        app.init_resource::<crate::wind::WindSettings>();
        app.init_asset::<WorldAsset>();
        app.init_asset::<Gltf>();

        let Ok(sword_id) = ContentId::new("iron_sword") else {
            panic!("valid sword id");
        };
        let sword_def = ModelAssetDef {
            id: sword_id.clone(),
            glb_path: "assets/models/iron_sword.glb".to_string(),
            ahmt_path: String::new(),
            procedural: None,
            scene_index: 0,
            scale: 1.0,
            axis_scale: [1.0, 1.0, 1.0],
            y_offset: 0.0,
            yaw_offset_deg: 0.0,
            collider: ColliderSpec::None,
            sockets: ModelSockets::default(),
            animations: AnimationClips::default(),
        };
        if let Some(mut db) = app.world_mut().get_resource_mut::<ModelDatabaseResource>()
            && let Err(err) = db.0.insert(sword_def)
        {
            panic!("failed inserting sword_def: {err}");
        }

        // 1. Spawn procedural Biped actor and verify equipment socket binding under hand_r.
        let proc_def = sample_actor_def("proc_hero", "");
        let mut equipment = AvatarEquipment::default();
        equipment.equipped.insert(EquipmentSocket::HandR, sword_id);
        let root = app
            .world_mut()
            .spawn((
                Transform::default(),
                GlobalTransform::default(),
                Visibility::default(),
                AvatarAnimationState::default(),
                equipment,
            ))
            .id();
        let attach_out = app.world_mut().run_system_once(
            move |mut commands: Commands, mut visuals: ModelVisualParams| {
                attach_actor_visual(
                    &mut commands,
                    root,
                    &proc_def,
                    3,
                    ProcLod::Lod0,
                    &mut visuals,
                )
            },
        );
        assert!(attach_out.ok().flatten().is_some());

        app.update();

        let (hand_bone, rig_graph_built) = {
            let Some(rig) = app.world().get::<AvatarRig>(root) else {
                panic!("AvatarRig missing");
            };
            let Some(skel) = app.world().get::<BoundActorSkeleton>(root) else {
                panic!("BoundActorSkeleton missing");
            };
            let Some(&(hand_e, _)) = skel.bones.get("hand_r") else {
                panic!("hand_r bone missing");
            };
            (hand_e, rig.graph_built)
        };
        assert!(rig_graph_built);
        let Some(eq) = app.world().get::<AvatarEquipment>(root) else {
            panic!("AvatarEquipment missing");
        };
        let Some(&attached_entity) = eq.attached_entities.get(&EquipmentSocket::HandR) else {
            panic!("iron_sword must attach to hand_r socket");
        };
        let Some(parent) = app.world().get::<ChildOf>(attached_entity) else {
            panic!("attached equipment must have ChildOf");
        };
        assert_eq!(parent.0, hand_bone);

        // 2. Verify bones advance across Walk, AttackMelee, and Die.
        for action in [
            AnimationAction::Walk,
            AnimationAction::AttackMelee,
            AnimationAction::Die,
        ] {
            let before = snapshot_bone_transforms(&app, root);
            if let Some(mut state) = app.world_mut().get_mut::<AvatarAnimationState>(root) {
                state.request(action, 0.1);
            }
            app.update();
            let after = snapshot_bone_transforms(&app, root);
            assert!(
                any_bone_moved(&before, &after),
                "bones must animate during {action:?}"
            );
            let Some(skel) = app.world().get::<BoundActorSkeleton>(root) else {
                panic!("BoundActorSkeleton missing");
            };
            assert!(
                skel.phase > 0.0,
                "phase must advance during {action:?}, got {}",
                skel.phase
            );
        }

        // 3. Verify phase and bone transforms freeze when ScreenState::time_frozen() is true.
        app.world_mut()
            .resource_mut::<ScreenState>()
            .open(Screen::Pause);
        let (phase_before_pause, one_shot_before_pause) = {
            let Some(skel) = app.world().get::<BoundActorSkeleton>(root) else {
                panic!("BoundActorSkeleton missing");
            };
            (skel.phase, skel.one_shot_t)
        };
        let bones_before_pause = snapshot_bone_transforms(&app, root);
        app.update();
        let (phase_after_pause, one_shot_after_pause) = {
            let Some(skel) = app.world().get::<BoundActorSkeleton>(root) else {
                panic!("BoundActorSkeleton missing");
            };
            (skel.phase, skel.one_shot_t)
        };
        let bones_after_pause = snapshot_bone_transforms(&app, root);
        assert_eq!(phase_before_pause, phase_after_pause);
        assert_eq!(one_shot_before_pause, one_shot_after_pause);
        assert_eq!(
            bones_before_pause, bones_after_pause,
            "bone transforms must remain bit-for-bit frozen while paused"
        );

        // 4. Verify .glb override precedence over procedural actor spec.
        let glb_def = sample_actor_def("override_hero", "assets/models/hero.glb");
        let glb_root = app
            .world_mut()
            .spawn((
                Transform::default(),
                GlobalTransform::default(),
                Visibility::default(),
            ))
            .id();
        let glb_out = app.world_mut().run_system_once(
            move |mut commands: Commands, mut visuals: ModelVisualParams| {
                attach_actor_visual(
                    &mut commands,
                    glb_root,
                    &glb_def,
                    1,
                    ProcLod::Lod0,
                    &mut visuals,
                )
            },
        );
        assert_eq!(glb_out.ok().flatten(), Some(glb_root));
        let Some(glb_rig) = app.world().get::<AvatarRig>(glb_root) else {
            panic!("GLB override actor must have AvatarRig");
        };
        assert!(!glb_rig.graph_built);
        assert!(app.world().get::<WorldAssetRoot>(glb_root).is_some());
        assert!(app.world().get::<BoundActorSkeleton>(glb_root).is_none());
    }
}
