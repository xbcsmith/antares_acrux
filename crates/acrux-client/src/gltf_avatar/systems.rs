// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! ECS systems driving GLTF skeletal animation graphs and bone-socket equipment attachments.

use super::{
    AvatarAnimationState, AvatarEquipment, AvatarRig, ModelDatabaseResource, SocketAttachment,
};
use crate::actor_animator::BoundActorSkeleton;
use crate::procedural_models::{
    ModelVisualParams, attach_model_visual, attach_skinned_ahmt_gear,
    attach_skinned_procedural_gear, refresh_actor_body_coverage, stable_variant_seed,
};
use acrux_domain::models::{AnimationAction, EquipmentSocket, ModelAssetDef, ModelVisualSource};
use acrux_domain::procedural::{BodyPlan, GearTemplate, HumanoidTemplate, ProceduralModelSpec};
use acrux_domain::types::ContentId;
use acrux_terrain::ProcLod;
use acrux_terrain::procgen::{
    BodyCoverageMask, compute_back_weapon_transform, compute_hand_gear_transform,
    compute_head_gear_fit, generate_gear_with_template,
};
use bevy::gltf::Gltf;
use bevy::prelude::*;
use std::collections::HashMap;
use std::time::Duration;

fn find_descendant<F>(
    root: Entity,
    children_q: &Query<&Children>,
    mut predicate: F,
) -> Option<Entity>
where
    F: FnMut(Entity) -> bool,
{
    let mut stack = vec![root];
    while let Some(entity) = stack.pop() {
        if predicate(entity) {
            return Some(entity);
        }
        if let Ok(children) = children_q.get(entity) {
            for child in children.iter() {
                stack.push(child);
            }
        }
    }
    None
}

/// Builds a Bevy [`AnimationGraph`] once an avatar's [`Gltf`] asset and descendant
/// [`AnimationPlayer`] are both present, then starts playing the desired initial clip.
pub fn setup_avatar_animation_graphs(
    mut commands: Commands,
    gltfs: Option<Res<Assets<Gltf>>>,
    mut graphs: Option<ResMut<Assets<AnimationGraph>>>,
    children_q: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
    mut avatars: Query<(Entity, &mut AvatarRig, Option<&mut AvatarAnimationState>)>,
) {
    let (Some(gltfs), Some(graphs)) = (gltfs.as_deref(), graphs.as_deref_mut()) else {
        return;
    };

    for (avatar_entity, mut rig, anim_state) in &mut avatars {
        if rig.graph_built {
            continue;
        }
        let Some(gltf) = gltfs.get(&rig.gltf_handle) else {
            continue;
        };
        let Some(player_entity) =
            find_descendant(avatar_entity, &children_q, |e| players.contains(e))
        else {
            continue;
        };

        let mut graph = AnimationGraph::new();
        let mut node_indices = HashMap::new();
        for (action, clip_name) in rig.clips.all_entries() {
            if let Some(clip_handle) = gltf.named_animations.get(clip_name) {
                let node_idx = graph.add_clip(clip_handle.clone(), 1.0, graph.root);
                node_indices.insert(action, node_idx);
            }
        }

        let graph_handle = graphs.add(graph);
        let mut transitions = AnimationTransitions::new();

        let (desired_action, should_loop) = anim_state
            .as_deref()
            .map(|s| (s.desired, s.looping))
            .unwrap_or((AnimationAction::Idle, true));

        let chosen = node_indices
            .get(&desired_action)
            .copied()
            .map(|idx| (desired_action, idx))
            .or_else(|| {
                node_indices
                    .get(&AnimationAction::Idle)
                    .copied()
                    .map(|idx| (AnimationAction::Idle, idx))
            })
            .or_else(|| node_indices.iter().next().map(|(&a, &idx)| (a, idx)));

        let mut started_action = None;
        if let Some((action, node_idx)) = chosen
            && let Ok(mut player) = players.get_mut(player_entity)
        {
            let active_anim = transitions.play(&mut player, node_idx, Duration::ZERO);
            if should_loop || AvatarAnimationState::is_looping_action(action) {
                active_anim.repeat();
            }
            started_action = Some(action);
        }

        commands
            .entity(player_entity)
            .insert((AnimationGraphHandle(graph_handle), transitions));

        rig.node_indices = node_indices;
        rig.graph_built = true;

        if let Some(mut state) = anim_state {
            state.active = started_action;
        }
    }
}

/// Watches [`AvatarAnimationState`] changes and cross-fades the descendant [`AnimationPlayer`].
pub fn drive_avatar_animation_transitions(
    children_q: Query<&Children>,
    mut players: Query<(&mut AnimationPlayer, &mut AnimationTransitions)>,
    mut avatars: Query<(Entity, &AvatarRig, &mut AvatarAnimationState)>,
) {
    for (avatar_entity, rig, mut state) in &mut avatars {
        if !rig.graph_built {
            continue;
        }
        if state.active == Some(state.desired) {
            // Ground speed changes while the same gait keeps playing.
            if let Some(&node_idx) = rig.node_indices.get(&state.desired)
                && let Some(player_entity) =
                    find_descendant(avatar_entity, &children_q, |e| players.contains(e))
                && let Ok((mut player, _)) = players.get_mut(player_entity)
                && player
                    .animation(node_idx)
                    .is_some_and(|a| (a.speed() - state.playback_rate).abs() > 0.01)
                && let Some(active) = player.animation_mut(node_idx)
            {
                active.set_speed(state.playback_rate);
            }
            continue;
        }
        let Some(&node_idx) = rig.node_indices.get(&state.desired) else {
            continue;
        };
        let Some(player_entity) =
            find_descendant(avatar_entity, &children_q, |e| players.contains(e))
        else {
            continue;
        };
        if let Ok((mut player, mut transitions)) = players.get_mut(player_entity) {
            let duration = Duration::from_secs_f32(state.blend_secs.max(0.0));
            let active_anim = transitions.play(&mut player, node_idx, duration);
            active_anim.set_speed(state.playback_rate);
            if state.looping {
                active_anim.repeat();
            }
            state.active = Some(state.desired);
        }
    }
}

/// Spawns and parents equipped `.glb`, skinned `.ahmt`, or procedural item models onto matching skeleton bones.
#[allow(clippy::too_many_arguments)]
pub fn sync_avatar_equipment_sockets(
    mut commands: Commands,
    model_db: Res<ModelDatabaseResource>,
    mut visuals: ModelVisualParams,
    children_q: Query<&Children>,
    names_q: Query<&Name>,
    attachments_q: Query<&SocketAttachment>,
    mut avatars: Query<(
        Entity,
        &AvatarRig,
        Option<&mut BoundActorSkeleton>,
        &mut AvatarEquipment,
    )>,
) {
    for (avatar_entity, rig, mut bound_skel, mut equipment) in &mut avatars {
        let sockets_to_remove: Vec<EquipmentSocket> = equipment
            .attached_entities
            .iter()
            .filter_map(|(socket, &attached_entity)| {
                let desired = equipment.equipped.get(socket);
                let current_matches = desired.is_some_and(|desired_id| {
                    attachments_q
                        .get(attached_entity)
                        .is_ok_and(|att| &att.model_id == desired_id)
                });
                if current_matches {
                    None
                } else {
                    Some(socket.clone())
                }
            })
            .collect();

        for socket in sockets_to_remove {
            if let Some(old_entity) = equipment.attached_entities.remove(&socket) {
                commands.entity(old_entity).despawn();
            }
        }

        let desired_items: Vec<(EquipmentSocket, ContentId)> = equipment
            .equipped
            .iter()
            .filter(|(socket, _)| !equipment.attached_entities.contains_key(*socket))
            .map(|(s, id)| (s.clone(), id.clone()))
            .collect();

        for (socket, item_model_id) in desired_items {
            let Some(item_def) = model_db.0.get(&item_model_id) else {
                continue;
            };
            if let Some(ModelVisualSource::Ahmt { path }) = item_def.visual_source()
                && let Some(skel) = bound_skel.as_deref()
            {
                if let Some(attachment_entity) = attach_skinned_ahmt_gear(
                    &mut commands,
                    skel,
                    item_def,
                    path,
                    socket.clone(),
                    &mut visuals,
                ) {
                    equipment
                        .attached_entities
                        .insert(socket, attachment_entity);
                }
                continue;
            }
            if let Some(ModelVisualSource::Procedural(ProceduralModelSpec::Gear(gear_spec))) =
                item_def.visual_source()
                && gear_spec.template.is_skinned()
                && let Some(skel) = bound_skel.as_deref()
            {
                if let Some(attachment_entity) = attach_skinned_procedural_gear(
                    &mut commands,
                    skel,
                    item_def,
                    gear_spec,
                    socket.clone(),
                    &mut visuals,
                ) {
                    equipment
                        .attached_entities
                        .insert(socket, attachment_entity);
                }
                continue;
            }
            let bone_name = rig.sockets.bone_name(&socket).or_else(|| {
                if matches!(&socket, EquipmentSocket::Custom(key) if key == "back_weapon") {
                    rig.sockets
                        .bone_name(&EquipmentSocket::Back)
                        .or(Some("back"))
                } else {
                    None
                }
            });
            let Some(bone_name) = bone_name else {
                continue;
            };
            let Some(bone_entity) = find_descendant(avatar_entity, &children_q, |e| {
                names_q.get(e).is_ok_and(|n| n.as_str() == bone_name)
            }) else {
                continue;
            };

            let socket_tf =
                socket_fit_transform(&socket, bound_skel.as_deref(), item_def, &mut visuals);
            let attachment_entity = commands
                .spawn((
                    SocketAttachment {
                        socket: socket.clone(),
                        model_id: item_model_id.clone(),
                    },
                    socket_tf,
                    Visibility::default(),
                    ChildOf(bone_entity),
                ))
                .id();

            let variant_seed = stable_variant_seed(item_model_id.as_str(), 0);
            attach_model_visual(
                &mut commands,
                attachment_entity,
                item_def,
                variant_seed,
                ProcLod::Lod0,
                &mut visuals,
            );
            equipment
                .attached_entities
                .insert(socket, attachment_entity);
        }

        if let Some(skel) = bound_skel.as_deref_mut() {
            let mask = compute_body_coverage_mask(&equipment, &model_db);
            refresh_actor_body_coverage(&mut commands, skel, mask, &mut visuals);
        }
    }
}

fn compute_body_coverage_mask(
    equipment: &AvatarEquipment,
    model_db: &ModelDatabaseResource,
) -> BodyCoverageMask {
    let mut mask = BodyCoverageMask::default();
    for (socket, model_id) in &equipment.equipped {
        let Some(item_def) = model_db.0.get(model_id) else {
            continue;
        };
        let template = match item_def.visual_source() {
            Some(ModelVisualSource::Procedural(ProceduralModelSpec::Gear(g))) => Some(g.template),
            _ => None,
        };
        match socket {
            EquipmentSocket::Chest => match template {
                Some(GearTemplate::FemaleLeatherTunic) => {
                    mask.hide_torso = true;
                    mask.hide_arms = true;
                    mask.suppress_waist_relief = true;
                }
                Some(GearTemplate::MageRobe) => {
                    mask.hide_torso = true;
                    mask.suppress_waist_relief = true;
                }
                Some(GearTemplate::LeatherTunic) | None => {
                    mask.hide_torso = true;
                    mask.suppress_waist_relief = true;
                }
                _ => {}
            },
            EquipmentSocket::Custom(key) => match key.as_str() {
                "legs" => {
                    mask.hide_legs = true;
                    mask.suppress_waist_relief = true;
                    mask.suppress_boot_relief = true;
                }
                "boots" => {
                    mask.hide_feet = true;
                    mask.suppress_boot_relief = true;
                }
                "hands" => {
                    mask.hide_hands = true;
                }
                "waist" => {
                    mask.suppress_waist_relief = true;
                }
                _ => {}
            },
            _ => {}
        }
    }
    mask
}

/// Computes a measured, wearer-proportional socket transform so rigid `head` gear
/// encloses the wearer's actual skull bounds cleanly, rigid `hand_r`/`hand_l`
/// weapons and shields orient forward out of the grip rather than up into the arm,
/// and out-of-combat `back_weapon` gear rests diagonally across the upper back.
fn socket_fit_transform(
    socket: &EquipmentSocket,
    bound_skel: Option<&BoundActorSkeleton>,
    item_def: &ModelAssetDef,
    visuals: &mut ModelVisualParams<'_>,
) -> Transform {
    if matches!(socket, EquipmentSocket::Custom(key) if key == "back_weapon") {
        let template = match item_def.visual_source() {
            Some(ModelVisualSource::Procedural(ProceduralModelSpec::Gear(gear_spec))) => {
                Some(gear_spec.template)
            }
            _ => None,
        };
        let (translation, rotation) = compute_back_weapon_transform(template);
        return Transform {
            translation,
            rotation,
            scale: Vec3::ONE,
        };
    }
    if matches!(*socket, EquipmentSocket::HandR | EquipmentSocket::HandL) {
        let template = match item_def.visual_source() {
            Some(ModelVisualSource::Procedural(ProceduralModelSpec::Gear(gear_spec))) => {
                Some(gear_spec.template)
            }
            _ => None,
        };
        let (translation, rotation) =
            compute_hand_gear_transform(*socket == EquipmentSocket::HandL, template);
        return Transform {
            translation,
            rotation,
            scale: Vec3::ONE,
        };
    }
    if *socket != EquipmentSocket::Head {
        return Transform::IDENTITY;
    }
    let Some(skel) = bound_skel else {
        return Transform::IDENTITY;
    };

    if let Some((skull_min, skull_max)) = skel.head_bounds
        && let Some(ModelVisualSource::Procedural(ProceduralModelSpec::Gear(gear_spec))) =
            item_def.visual_source()
    {
        let custom = gear_spec
            .template_path
            .as_deref()
            .and_then(|p| visuals.load_campaign_ahmt(p));
        let gear_mesh = generate_gear_with_template(gear_spec, 0, ProcLod::Lod0, custom.as_deref());
        if !gear_mesh.is_empty() {
            let (translation, scale) = compute_head_gear_fit(
                skull_min,
                skull_max,
                Vec3::from_array(gear_mesh.bounds_min),
                Vec3::from_array(gear_mesh.bounds_max),
                Some(gear_spec.template),
            );
            return Transform {
                translation,
                rotation: Quat::IDENTITY,
                scale,
            };
        }
    }

    let BodyPlan::Biped(ref biped) = skel.body_plan else {
        return Transform::IDENTITY;
    };
    let h_scale = (biped.height_m / 1.80) * (biped.head_ratio / 0.13);
    let bulk_w = biped.build_bulk.powf(0.22);
    let y_nudge = if matches!(
        biped.template,
        HumanoidTemplate::MaleStout | HumanoidTemplate::FemaleStout
    ) {
        0.032 * biped.height_m
    } else {
        0.0
    };
    Transform {
        translation: Vec3::new(0.0, y_nudge, 0.0),
        rotation: Quat::IDENTITY,
        scale: Vec3::new(h_scale * bulk_w, h_scale, h_scale * bulk_w),
    }
}
