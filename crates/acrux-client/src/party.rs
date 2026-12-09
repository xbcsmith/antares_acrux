// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Party avatar spawning, the simulation bridge, and transform/animation sync.

use crate::area_loader::{
    ActiveCampaign, AreaActorEntity, AreaEntity, AreaInteractableEntity, AreaWaypointEntity,
};
use crate::gltf_avatar::{
    AvatarAnimationState, AvatarEquipment, AvatarRig, GlbHandleCache, ModelDatabaseResource,
    attach_glb_model, collider_from_spec, spec_half_extents,
};
use crate::movement_world::ClientMovementWorld;
use crate::session::{
    AcruxSet, CameraState, GameLog, GameSession, InteractableEntity, PartyAvatar, SimCommand,
    SimEvent, WorldLayer, ensure_session,
};
use crate::sky::SkyClock;
use crate::terrain_render::{ActiveTerrainState, TerrainFocus};
use acrux_domain::interaction::InteractableKind;
use acrux_domain::models::{AnimationAction, EquipmentSocket};
use acrux_domain::party::Character;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sim::SimInteractable;
use avian3d::prelude::{CollisionLayers, LayerMask, SpatialQuery};
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap};

/// Frames to wait for floor colliders before spawning the party anyway.
const MAX_PHYSICS_WAIT_FRAMES: u32 = 30;
const INTERACT_ANIMATION_SECS: f32 = 0.7;
const TURN_SMOOTHING: f32 = 18.0;

/// Which area the party has been spawned into.
#[derive(Resource, Debug, Default)]
pub struct PartySpawnState {
    /// Area whose party and interactables are ready.
    pub spawned_area: Option<ContentId>,
    waited_frames: u32,
}

/// Remaining seconds of a one-shot interaction animation.
#[derive(Component, Debug, Clone, Copy)]
pub struct InteractingTimer(pub f32);

fn party_spawn_point(waypoints: &Query<(&AreaWaypointEntity, &Transform)>) -> (Vec3, f32) {
    let tagged = waypoints
        .iter()
        .find(|(w, _)| w.tags.iter().any(|t| t == "party_spawn"));
    let chosen = tagged.or_else(|| {
        waypoints
            .iter()
            .min_by(|a, b| a.0.waypoint_id.cmp(&b.0.waypoint_id))
    });
    chosen.map_or((Vec3::ZERO, 0.0), |(_, tf)| {
        let forward = tf.rotation * Vec3::Z;
        (tf.translation, forward.x.atan2(forward.z))
    })
}

fn spawn_avatar(
    commands: &mut Commands,
    area_id: &ContentId,
    slot: usize,
    member: &Character,
    model_db: &ModelDatabaseResource,
    asset_server: Option<&AssetServer>,
    glb_cache: &mut GlbHandleCache,
) {
    let equipped: BTreeMap<EquipmentSocket, ContentId> = member
        .equipment
        .iter()
        .map(|(k, v)| (EquipmentSocket::from_key(k), v.clone()))
        .collect();

    let root = commands
        .spawn((
            AreaEntity {
                area_id: area_id.clone(),
            },
            PartyAvatar {
                uid: member.uid,
                slot,
            },
            Name::new(member.name.clone()),
            Transform {
                translation: Vec3::from_array(member.position.to_array()),
                rotation: Quat::from_rotation_y(member.yaw_rad),
                scale: Vec3::ONE,
            },
            Visibility::default(),
            AvatarAnimationState::default(),
            AvatarEquipment {
                equipped,
                attached_entities: BTreeMap::new(),
            },
        ))
        .id();

    let Some(model_def) = model_db.0.get(&member.model_id) else {
        warn!("Party member '{}' has unknown model", member.id);
        return;
    };
    if let Some(collider) = collider_from_spec(&model_def.collider) {
        commands.entity(root).insert((
            collider,
            CollisionLayers::new(WorldLayer::Actor, LayerMask::ALL),
        ));
    }
    let gltf = asset_server
        .map(|server| glb_cache.load_gltf(server, &model_def.glb_path))
        .unwrap_or_default();
    commands
        .entity(root)
        .insert(AvatarRig::from_def(model_def, gltf));
    if let Some(server) = asset_server {
        let scene = glb_cache.load_scene(server, &model_def.glb_path, model_def.scene_index);
        attach_glb_model(commands, root, model_def, scene);
    }
}

/// Spawns the party and registers interactables once a newly loaded area is ready.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn setup_area_session(
    mut commands: Commands,
    campaign: Option<Res<ActiveCampaign>>,
    mut state: ResMut<PartySpawnState>,
    mut session: ResMut<GameSession>,
    mut log: ResMut<GameLog>,
    mut camera: ResMut<CameraState>,
    terrain: Option<Res<ActiveTerrainState>>,
    spatial: Option<SpatialQuery>,
    model_db: Res<ModelDatabaseResource>,
    asset_server: Option<Res<AssetServer>>,
    mut glb_cache: ResMut<GlbHandleCache>,
    waypoints: Query<(&AreaWaypointEntity, &Transform)>,
    actors: Query<(Entity, &AreaActorEntity, &Transform)>,
    props: Query<(Entity, &AreaInteractableEntity, &Transform)>,
) {
    let Some(campaign) = campaign else {
        return;
    };
    let Some(area_id) = campaign.loaded_area_id.clone() else {
        return;
    };
    if state.spawned_area.as_ref() == Some(&area_id) {
        return;
    }
    let Some(area) = campaign.database.area(&area_id) else {
        return;
    };

    let sampler = terrain.as_ref().and_then(|t| t.sampler.clone());
    let (mut spawn, yaw) = party_spawn_point(&waypoints);
    if let Some(sampler) = &sampler {
        spawn.y = sampler.sample_height(spawn.x, spawn.z);
    }
    let spatial = spatial.as_ref();
    let world = ClientMovementWorld {
        sampler: sampler.as_deref(),
        spatial,
    };

    // Indoors, wait until the floor under the spawn point can be queried.
    if sampler.is_none()
        && spatial.is_some()
        && world.ground_height(spawn.x, spawn.z, spawn.y).is_none()
        && state.waited_frames < MAX_PHYSICS_WAIT_FRAMES
    {
        state.waited_frames += 1;
        return;
    }

    session.0.clear_area();
    let spawn_pos = WorldPos::from_xyz(spawn.x, spawn.y, spawn.z);
    match &campaign.database.party {
        Some(definition) => match session.0.spawn_party(definition, spawn_pos, yaw, &world) {
            Ok(party) => {
                for (slot, member) in party.members().iter().enumerate() {
                    spawn_avatar(
                        &mut commands,
                        &area_id,
                        slot,
                        member,
                        &model_db,
                        asset_server.as_deref(),
                        &mut glb_cache,
                    );
                }
            }
            Err(err) => error!("Failed to spawn party: {err}"),
        },
        None => warn!("Campaign has no data/party.ron; no party to control"),
    }

    let default_radius = campaign.database.config.controls.interaction_radius_m;
    let mut register = |entity: Entity,
                        name: &str,
                        kind: InteractableKind,
                        model_id: &ContentId,
                        radius: Option<f32>,
                        transform: &Transform| {
        let half_extents = model_db
            .0
            .get(model_id)
            .and_then(|m| spec_half_extents(&m.collider))
            .unwrap_or(Vec3::splat(0.35));
        let uid = session.0.register_interactable(SimInteractable {
            name: name.to_string(),
            kind,
            position: WorldPos::from_xyz(
                transform.translation.x,
                transform.translation.y,
                transform.translation.z,
            ),
            radius_m: radius.unwrap_or(default_radius),
        });
        commands.entity(entity).insert(InteractableEntity {
            uid,
            name: name.to_string(),
            kind,
            half_extents,
        });
    };
    for (entity, actor, transform) in &actors {
        if let Some(def) = area.actors.iter().find(|a| a.id == actor.actor_id) {
            register(
                entity,
                &def.name,
                def.kind.into(),
                &def.model_id,
                None,
                transform,
            );
        }
    }
    for (entity, prop, transform) in &props {
        if let Some(def) = area.interactables.iter().find(|d| d.id == prop.def_id) {
            register(
                entity,
                &def.name,
                def.kind.into(),
                &def.model_id,
                def.interaction_radius_m,
                transform,
            );
        }
    }

    camera.focus = spawn;
    log.push(format!("You enter {}.", area.name));
    state.spawned_area = Some(area_id);
    state.waited_frames = 0;
}

fn log_event(log: &mut GameLog, session: &GameSession, event: &GameEvent) {
    let member_name = |uid: EntityUid| {
        session
            .0
            .party()
            .and_then(|p| p.member(uid))
            .map_or_else(|| "Someone".to_string(), |m| m.name.clone())
    };
    match event {
        GameEvent::LeadChanged { entity_uid } => {
            log.push(format!("{} takes the lead.", member_name(*entity_uid)));
        }
        GameEvent::Interacted {
            actor_uid,
            kind,
            name,
            ..
        } => log.push(format!(
            "{}: {} {name}.",
            member_name(*actor_uid),
            kind.verb()
        )),
        GameEvent::InteractionQueued {
            actor_uid,
            target_uid,
        } => {
            if let Some(target) = session.0.interactable(*target_uid) {
                log.push(format!(
                    "{} approaches {}.",
                    member_name(*actor_uid),
                    target.name
                ));
            }
        }
        GameEvent::MovementBlocked { entity_uid } => {
            log.push(format!("{} cannot get there.", member_name(*entity_uid)));
        }
        GameEvent::CommandRejected { reason } => log.push(format!("Cannot do that: {reason}.")),
        GameEvent::AreaLoaded { .. }
        | GameEvent::EntityMoved { .. }
        | GameEvent::MoveOrdered { .. }
        | GameEvent::InteractionCancelled { .. }
        | GameEvent::FormationChanged { .. }
        | GameEvent::FollowModeChanged { .. }
        | GameEvent::MemberHoldChanged { .. }
        | GameEvent::DoorStateChanged { .. }
        | GameEvent::DoorLocked { .. }
        | GameEvent::AlertChanged { .. }
        | GameEvent::TriggerEntered { .. }
        | GameEvent::CompanionCaughtUp { .. } => {}
    }
}

/// Applies queued [`SimCommand`]s, advances the simulation, and publishes events.
#[allow(clippy::too_many_arguments)]
fn run_simulation(
    time: Res<Time>,
    mut incoming: MessageReader<SimCommand>,
    mut outgoing: MessageWriter<SimEvent>,
    mut session: ResMut<GameSession>,
    mut log: ResMut<GameLog>,
    terrain: Option<Res<ActiveTerrainState>>,
    spatial: Option<SpatialQuery>,
) {
    let sampler = terrain.as_ref().and_then(|t| t.sampler.clone());
    let world = ClientMovementWorld {
        sampler: sampler.as_deref(),
        spatial: spatial.as_ref(),
    };
    let advance = GameCommand::Advance {
        delta_secs: time.delta_secs(),
    };
    for command in incoming.read().map(|c| c.0.clone()).chain([advance]) {
        for event in session.0.step_with_world(command, &world) {
            log_event(&mut log, &session, &event);
            outgoing.write(SimEvent(event));
        }
    }
}

fn sync_avatars(
    time: Res<Time>,
    session: Res<GameSession>,
    mut events: MessageReader<SimEvent>,
    mut commands: Commands,
    mut avatars: Query<(
        Entity,
        &PartyAvatar,
        &mut Transform,
        &mut AvatarAnimationState,
        Option<&mut InteractingTimer>,
    )>,
) {
    let Some(party) = session.0.party() else {
        events.clear();
        return;
    };
    let members: HashMap<EntityUid, &Character> =
        party.members().iter().map(|m| (m.uid, m)).collect();
    let interacting: Vec<EntityUid> = events
        .read()
        .filter_map(|e| match e.0 {
            GameEvent::Interacted { actor_uid, .. } => Some(actor_uid),
            _ => None,
        })
        .collect();
    let blend = 1.0 - (-TURN_SMOOTHING * time.delta_secs()).exp();

    for (entity, avatar, mut transform, mut animation, timer) in &mut avatars {
        let Some(member) = members.get(&avatar.uid) else {
            continue;
        };
        transform.translation = Vec3::from_array(member.position.to_array());
        transform.rotation = transform
            .rotation
            .slerp(Quat::from_rotation_y(member.yaw_rad), blend);

        if interacting.contains(&avatar.uid) {
            commands
                .entity(entity)
                .insert(InteractingTimer(INTERACT_ANIMATION_SECS));
            animation.request(AnimationAction::Interact, 0.1);
            continue;
        }
        let moving = session.0.is_moving(avatar.uid);
        if let Some(mut timer) = timer {
            timer.0 -= time.delta_secs();
            if timer.0 > 0.0 && !moving {
                continue;
            }
            commands.entity(entity).remove::<InteractingTimer>();
        }
        let action = match (moving, session.0.is_running()) {
            (false, _) => AnimationAction::Idle,
            (true, true) => AnimationAction::Run,
            (true, false) => AnimationAction::Walk,
        };
        if animation.desired != action {
            animation.request(action, 0.2);
        }
    }
}

/// Keeps terrain streaming and the sky clock following the camera and simulation.
fn sync_world_focus(
    session: Res<GameSession>,
    camera: Res<CameraState>,
    clock: Option<ResMut<SkyClock>>,
    mut anchors: Query<&mut Transform, With<TerrainFocus>>,
) {
    for mut anchor in &mut anchors {
        anchor.translation = camera.focus;
    }
    if let Some(mut clock) = clock {
        clock.time_scale_minutes_per_sec = 0.0;
        clock.time = session.0.time;
    }
}

fn spawn_terrain_anchor(mut commands: Commands) {
    commands.spawn((TerrainFocus, Transform::default()));
}

/// Spawns party avatars and runs the authoritative simulation.
///
/// Add after [`crate::AcruxPhase1Plugin`].
pub struct PartyPlugin;

impl Plugin for PartyPlugin {
    fn build(&self, app: &mut App) {
        ensure_session(app);
        app.init_resource::<PartySpawnState>()
            .add_systems(Startup, spawn_terrain_anchor)
            .add_systems(
                Update,
                (
                    (setup_area_session, run_simulation)
                        .chain()
                        .in_set(AcruxSet::Simulate),
                    (sync_avatars, sync_world_focus).in_set(AcruxSet::Sync),
                ),
            );
    }
}
