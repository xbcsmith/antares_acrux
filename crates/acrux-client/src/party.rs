// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Party avatar spawning, the simulation bridge, and transform/animation sync.

mod visuals;

use crate::actors::{
    AuthoredIdle, TURN_SMOOTHING, apply_animation, gait_animation, sync_actors, sync_crowd_agents,
};
use crate::area_loader::{
    ActiveCampaign, AreaActorEntity, AreaEntity, AreaInteractableEntity, AreaWaypointEntity,
    WfcPieceEntity, spawn_area_actor,
};
use crate::combat_anim::{CombatPose, expire_combat_poses, lay_down_bodies, start_combat_poses};
use crate::doors::{DoorPanel, apply_door_events, set_door_open};
use crate::event_log::log_event;
use crate::gltf_avatar::{
    AvatarAnimationState, AvatarEquipment, ModelDatabaseResource, collider_from_spec,
    spec_half_extents,
};
use crate::navigation::HostWorld;
use crate::procedural_models::{ModelVisualParams, attach_actor_visual, stable_variant_seed};
use crate::screens::ScreenTargets;
use crate::session::{
    AcruxSet, CameraState, ClientSettings, GameLog, GameSession, InteractableEntity, Occluder,
    PartyAvatar, SimCommand, SimEvent, WorldLayer, ensure_session,
};
use crate::sky::SkyClock;
use crate::terrain_render::{ActiveTerrainState, TerrainFocus};
use acrux_domain::areas::{AreaActorSpawn, AreaDefinition};
use acrux_domain::interaction::{ActorKind, InteractableDef, InteractableKind, PropKind};
use acrux_domain::items::ItemDatabase;
use acrux_domain::models::{AnimationAction, EquipmentSocket};
use acrux_domain::party::Character;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::script::ScriptNotice;
use acrux_protocol::{GameCommand, GameEvent};
use acrux_sim::{
    ActorSpawn, DoorState, ScriptSubject, SimInteractable, SimTrigger, SimWaypoint, Simulation,
};
use acrux_terrain::{ProcLod, TerrainSampler};
use avian3d::prelude::{CollisionLayers, LayerMask};
use bevy::prelude::*;
use std::collections::{BTreeMap, HashMap};
use visuals::{remove_defeated_monsters, sync_body_visuals, sync_equipment_models};

/// Frames to wait for floor colliders before spawning the party anyway.
const MAX_PHYSICS_WAIT_FRAMES: u32 = 30;
const INTERACT_ANIMATION_SECS: f32 = 0.7;

/// Which area the party has been spawned into.
#[derive(Resource, Debug, Default)]
pub struct PartySpawnState {
    /// Area whose party and interactables are ready.
    pub spawned_area: Option<ContentId>,
    /// Set after a loaded game: the restored party stays and only its avatars
    /// are spawned again. Cleared once the area is set up.
    pub keep_party: bool,
    /// Waypoint where the party arrives after a scripted area change.
    /// Consumed when the party spawns.
    pub spawn_waypoint: Option<String>,
    /// Exact position for the first party spawn, overriding waypoints. Used by
    /// the Campaign Builder's playtest (`--spawn`). Consumed when the party
    /// spawns.
    pub spawn_point: Option<WorldPos>,
    waited_frames: u32,
    rules_loaded: bool,
}

impl PartySpawnState {
    /// State whose first party spawn is at `point`.
    #[must_use]
    pub fn with_spawn_point(point: Option<WorldPos>) -> Self {
        Self {
            spawn_point: point,
            ..Self::default()
        }
    }
}

/// Remaining seconds of a one-shot interaction animation.
#[derive(Component, Debug, Clone, Copy)]
pub struct InteractingTimer(pub f32);

fn party_spawn_point(
    waypoints: &Query<(&AreaWaypointEntity, &Transform)>,
    wanted: Option<&str>,
) -> (Vec3, f32) {
    let named = wanted.and_then(|name| {
        waypoints
            .iter()
            .find(|(w, _)| w.waypoint_id.as_str() == name)
    });
    let tagged = named.or_else(|| {
        waypoints
            .iter()
            .find(|(w, _)| w.tags.iter().any(|t| t == "party_spawn"))
    });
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

pub(crate) fn spawn_avatar(
    commands: &mut Commands,
    area_id: &ContentId,
    slot: usize,
    member: &Character,
    items: &ItemDatabase,
    model_db: &ModelDatabaseResource,
    visuals: &mut ModelVisualParams<'_>,
) {
    let equipped: BTreeMap<EquipmentSocket, ContentId> = member
        .visible_equipment_with_stance(items, false)
        .into_iter()
        .map(|(k, v)| (EquipmentSocket::from_key(&k), v))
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
    let variant_seed = stable_variant_seed(member.id.as_str(), slot as u64);
    attach_actor_visual(
        commands,
        root,
        model_def,
        variant_seed,
        ProcLod::Lod0,
        visuals,
    );
}

/// Hands the area's waypoints and triggers to the simulation, with outdoor
/// waypoints standing on the terrain.
fn set_area_markers(
    simulation: &mut Simulation,
    area: &AreaDefinition,
    sampler: Option<&TerrainSampler>,
) {
    let waypoints = area
        .waypoints
        .iter()
        .map(|w| {
            let mut position = w.position;
            if let Some(sampler) = sampler {
                position.0[1] = sampler.sample_height(position.x(), position.z());
            }
            let marker = SimWaypoint {
                position,
                yaw_rad: w.yaw_deg.to_radians(),
            };
            (w.id.clone(), marker)
        })
        .collect();
    let triggers = area
        .triggers
        .iter()
        .map(|t| SimTrigger {
            id: t.id.clone(),
            position: t.position,
            shape: t.shape.clone(),
        })
        .collect();
    simulation.set_area_markers(waypoints, triggers);
}

/// Spawns the party and registers interactables once a newly loaded area is ready.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn setup_area_session(
    mut commands: Commands,
    campaign: Option<Res<ActiveCampaign>>,
    mut state: ResMut<PartySpawnState>,
    mut session: ResMut<GameSession>,
    mut log: ResMut<GameLog>,
    mut outgoing: MessageWriter<SimEvent>,
    mut commands_out: MessageWriter<SimCommand>,
    mut camera: ResMut<CameraState>,
    host: HostWorld,
    model_db: Res<ModelDatabaseResource>,
    mut visuals: ModelVisualParams,
    waypoints: Query<(&AreaWaypointEntity, &Transform)>,
    actors: Query<(Entity, &AreaActorEntity, &Transform)>,
    props: Query<(Entity, &AreaInteractableEntity, &Transform)>,
    pieces: Query<(&Transform, Option<&Occluder>), With<WfcPieceEntity>>,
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

    let sampler = host.sampler();
    let (mut spawn, yaw) = party_spawn_point(&waypoints, state.spawn_waypoint.as_deref());
    if let Some(point) = state.spawn_point {
        spawn = Vec3::from_array(point.to_array());
    }
    if let Some(sampler) = &sampler {
        spawn.y = sampler.sample_height(spawn.x, spawn.z);
    }

    // Indoors, wait until the floor under the spawn point can be queried.
    if sampler.is_none()
        && host.has_physics()
        && host.with_world(|world| world.ground_height(spawn.x, spawn.z, spawn.y).is_none())
        && state.waited_frames < MAX_PHYSICS_WAIT_FRAMES
    {
        state.waited_frames += 1;
        return;
    }

    if !state.rules_loaded {
        // Classes, items, spells, and monsters must be known before the party spawns.
        session.0.set_rules(campaign.database.rules.clone());
        session
            .0
            .set_script_library(campaign.database.scripts.clone());
        state.rules_loaded = true;
    }
    session.0.clear_area();
    session
        .0
        .set_automap_config(campaign.database.config.automap);
    let (is_indoor, level_height_m) = match &area.generator {
        acrux_domain::areas::AreaGenerator::DungeonWfc(cfg) => (true, cfg.level_height_m),
        acrux_domain::areas::AreaGenerator::Outdoor(_) => (false, 4.0),
    };
    session.0.set_area_metadata(
        area.id.clone(),
        area.name.clone(),
        is_indoor,
        level_height_m,
    );
    if is_indoor {
        let mut wall_cells = std::collections::BTreeSet::new();
        let cell_m = acrux_domain::automap::AUTOMAP_CELL_SIZE_M;
        for (transform, occluder) in &pieces {
            let Some(occ) = occluder else {
                continue;
            };
            if occ.half_extents.y <= 0.5 {
                continue;
            }
            let floor = session.0.floor_for_y(transform.translation.y);
            let yaw = transform.rotation.to_euler(EulerRot::YXZ).0;
            let (sin_y, cos_y) = yaw.sin_cos();
            let hx = occ.half_extents.x;
            let hz = occ.half_extents.z;
            let ax = (hx * cos_y).abs() + (hz * sin_y).abs();
            let az = (hx * sin_y).abs() + (hz * cos_y).abs();
            let cx = transform.translation.x;
            let cz = transform.translation.z;
            let gx0 = ((cx - ax) / cell_m).floor() as i32;
            let gx1 = ((cx + ax) / cell_m).floor() as i32;
            let gz0 = ((cz - az) / cell_m).floor() as i32;
            let gz1 = ((cz + az) / cell_m).floor() as i32;
            for gz in gz0..=gz1 {
                for gx in gx0..=gx1 {
                    let wx = (gx as f32 + 0.5) * cell_m - cx;
                    let wz = (gz as f32 + 0.5) * cell_m - cz;
                    let lx = wx * cos_y + wz * sin_y;
                    let lz = -wx * sin_y + wz * cos_y;
                    if lx.abs() <= hx + cell_m * 0.25 && lz.abs() <= hz + cell_m * 0.25 {
                        wall_cells.insert((floor, gx, gz));
                    }
                }
            }
        }
        session.0.set_area_wall_cells(wall_cells);
    }
    let spawn_pos = WorldPos::from_xyz(spawn.x, spawn.y, spawn.z);
    match (&campaign.database.party, state.keep_party) {
        (_, true) => {
            // A loaded game: keep the restored party and only bring back its avatars.
            if let Some(party) = session.0.party().cloned() {
                let items = &session.0.rules().items;
                for (slot, member) in party.members().iter().enumerate() {
                    spawn_avatar(
                        &mut commands,
                        &area_id,
                        slot,
                        member,
                        items,
                        &model_db,
                        &mut visuals,
                    );
                }
            }
        }
        (Some(definition), false) => match host.with_world(|world| {
            session
                .0
                .spawn_party(definition, spawn_pos, yaw, world)
                .cloned()
        }) {
            Ok(party) => {
                let items = &session.0.rules().items;
                for (slot, member) in party.members().iter().enumerate() {
                    spawn_avatar(
                        &mut commands,
                        &area_id,
                        slot,
                        member,
                        items,
                        &model_db,
                        &mut visuals,
                    );
                }
            }
            Err(err) => error!("Failed to spawn party: {err}"),
        },
        (None, false) => warn!("Campaign has no data/characters.ron; no party to control"),
    }

    // Actors defeated here on an earlier visit are not placed again.
    let fallen: Vec<&ContentId> = area
        .actors
        .iter()
        .filter(|a| session.0.is_defeated(&format!("{}/{}", area.id, a.id)))
        .map(|a| &a.id)
        .collect();

    // Nor are items the party has already picked up.
    let taken: Vec<&ContentId> = area
        .interactables
        .iter()
        .filter(|d| d.kind == PropKind::GroundItem)
        .filter(|d| session.0.is_defeated(&format!("{}/{}", area.id, d.id)))
        .map(|d| &d.id)
        .collect();

    let default_radius = campaign.database.config.controls.interaction_radius_m;
    // Bodies left on an earlier visit lie where they fell, instead of the actor.
    let mut laid_down: Vec<Entity> = Vec::new();
    for (entity, actor, transform) in &actors {
        let Some(def) = area.actors.iter().find(|a| a.id == actor.actor_id) else {
            continue;
        };
        if !fallen.contains(&&def.id) {
            continue;
        }
        let key = format!("{}/{}", area.id, def.id);
        let Some((uid, saved)) = session.0.register_area_body(&key, default_radius) else {
            continue;
        };
        let half_extents = model_db
            .0
            .get(&def.model_id)
            .and_then(|m| spec_half_extents(&m.collider))
            .unwrap_or(Vec3::splat(0.35));
        commands.entity(entity).insert((
            InteractableEntity {
                uid,
                name: saved.name,
                kind: InteractableKind::Body,
                half_extents,
            },
            Transform {
                translation: Vec3::from_array(saved.position.to_array()),
                ..*transform
            },
        ));
        laid_down.push(entity);
    }
    let suppressed_npcs: std::collections::BTreeSet<ContentId> = area
        .actors
        .iter()
        .filter(|def| def.kind == ActorKind::Npc)
        .filter_map(|def| def.definition_id.as_ref())
        .filter(|npc_id| session.0.should_suppress_npc(npc_id))
        .cloned()
        .collect();
    let mut register = |entity: Entity,
                        name: &str,
                        kind: InteractableKind,
                        model_id: &ContentId,
                        radius: Option<f32>,
                        transform: &Transform|
     -> EntityUid {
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
        uid
    };
    let mut spawned_actors = Vec::new();
    let mut buried = Vec::new();
    for (entity, actor, transform) in &actors {
        if laid_down.contains(&entity) {
            continue;
        }
        if let Some(def) = area.actors.iter().find(|a| a.id == actor.actor_id) {
            if fallen.contains(&&def.id) {
                buried.push(entity);
                continue;
            }
            if def.kind == ActorKind::Npc
                && def
                    .definition_id
                    .as_ref()
                    .is_some_and(|npc_id| suppressed_npcs.contains(npc_id))
            {
                debug!(
                    "Suppressing NPC '{}' ({:?}) on area spawn",
                    def.id, def.definition_id
                );
                buried.push(entity);
                continue;
            }
            let uid = register(
                entity,
                &def.name,
                def.kind.into(),
                &def.model_id,
                None,
                transform,
            );
            spawned_actors.push((entity, uid, def, *transform));
        }
    }
    let mut spawned_doors = Vec::new();
    let mut scripted_props: Vec<(EntityUid, &InteractableDef)> = Vec::new();
    for (entity, prop, transform) in &props {
        if let Some(def) = area.interactables.iter().find(|d| d.id == prop.def_id) {
            if taken.contains(&&def.id) {
                buried.push(entity);
                continue;
            }
            let uid = register(
                entity,
                &def.name,
                def.kind.into(),
                &def.model_id,
                def.interaction_radius_m,
                transform,
            );
            scripted_props.push((uid, def));
            if def.kind == PropKind::Door {
                let half_width = model_db
                    .0
                    .get(&def.model_id)
                    .and_then(|m| spec_half_extents(&m.collider))
                    .map_or(0.5, |h| h.x);
                spawned_doors.push((entity, uid, def, *transform, half_width));
            }
        }
    }

    for entity in buried {
        commands.entity(entity).try_despawn();
    }

    for (uid, def) in &scripted_props {
        if def.kind == PropKind::GroundItem {
            let key = format!("{}/{}", area.id, def.id);
            session
                .0
                .register_ground_item(*uid, key, def.contents.clone());
        }
    }

    // The simulation wants doors, then actors, then markers.
    for (entity, uid, def, closed, half_width) in spawned_doors {
        let state = session.0.register_area_door(
            uid,
            format!("{}/{}", area.id, def.id),
            DoorState {
                open: def.starts_open,
                locked: def.locked,
            },
        );
        let panel = DoorPanel { closed };
        commands.entity(entity).insert(panel);
        if state.open {
            set_door_open(&mut commands, entity, panel, half_width, true);
        }
    }
    let mut scripted_actors: Vec<(EntityUid, &AreaActorSpawn)> = Vec::new();
    for (entity, uid, def, transform) in spawned_actors {
        scripted_actors.push((uid, def));
        session
            .0
            .set_actor_key(uid, format!("{}/{}", area.id, def.id));
        session.0.register_actor(
            uid,
            ActorSpawn {
                kind: def.kind,
                position: WorldPos(transform.translation.to_array()),
                yaw_rad: def.yaw_deg.to_radians(),
                profile: def.ai_profile.clone(),
                route: def.waypoints.clone(),
                triggers: def.triggers.clone(),
            },
        );
        if def.kind == ActorKind::Monster
            && let Some(monster_id) = &def.definition_id
            && !session.0.bind_monster(uid, monster_id.clone())
        {
            warn!(
                "Monster '{}' uses unknown definition '{monster_id}'",
                def.name
            );
        }
        commands
            .entity(entity)
            .insert(AuthoredIdle(def.initial_animation));
    }
    set_area_markers(&mut session.0, area, sampler.as_deref());

    // Scripts bind last, once every subject they name exists.
    let mut events = Vec::new();
    session
        .0
        .register_area_scripts(area.id.clone(), area.scripts.clone());
    for trigger in &area.triggers {
        events.extend(session.0.bind_scripts(
            ScriptSubject::Trigger(trigger.id.clone()),
            trigger.scripts.clone(),
        ));
    }
    for (uid, def) in scripted_props {
        session.0.set_tag(uid, def.id.clone());
        events.extend(
            session
                .0
                .bind_scripts(ScriptSubject::Entity(uid), def.scripts.clone()),
        );
    }
    for (uid, def) in scripted_actors {
        session.0.set_tag(uid, def.id.clone());
        if let Some(definition_id) = &def.definition_id {
            events.extend(
                session
                    .0
                    .bind_actor_definition(uid, def.kind, definition_id),
            );
        }
    }
    for event in events {
        log_event(&mut log, &session, &event);
        outgoing.write(SimEvent(event));
    }

    // Tell the simulation where the party is, so saves, area hooks, and the
    // stronghold know. A loaded game already records its area, and announcing
    // it again would rerun the area's entry scripts.
    if !(state.keep_party && session.0.current_area() == Some(&area_id)) {
        commands_out.write(SimCommand(GameCommand::LoadArea {
            area_id: area_id.clone(),
        }));
    }

    camera.focus = spawn;
    log.push(format!("You enter {}.", area.name));
    state.spawned_area = Some(area_id);
    state.keep_party = false;
    state.spawn_waypoint = None;
    state.spawn_point = None;
    state.waited_frames = 0;
}

/// Acts on script notices that need the host: loads the area a script asked
/// for, and shows or removes actors that scripts spawned or despawned.
#[allow(clippy::too_many_arguments)]
fn apply_script_notices(
    mut events: MessageReader<SimEvent>,
    mut commands: Commands,
    mut campaign: Option<ResMut<ActiveCampaign>>,
    session: Option<Res<GameSession>>,
    mut screen_targets: Option<ResMut<ScreenTargets>>,
    mut state: ResMut<PartySpawnState>,
    terrain: Res<ActiveTerrainState>,
    model_db: Res<ModelDatabaseResource>,
    mut model_visuals: ModelVisualParams,
    visuals: Query<(Entity, &InteractableEntity), With<AreaActorEntity>>,
) {
    let Some(campaign) = campaign.as_deref_mut() else {
        events.clear();
        return;
    };
    for event in events.read() {
        let GameEvent::Script(notice) = &event.0 else {
            continue;
        };
        match notice {
            ScriptNotice::AreaTransitionRequested { area_id, waypoint } => {
                match campaign.request_area(area_id.clone()) {
                    Ok(()) => state.spawn_waypoint.clone_from(waypoint),
                    Err(err) => warn!("Script area transition ignored: {err}"),
                }
            }
            ScriptNotice::ActorSpawned {
                uid,
                definition_id,
                position,
            } => {
                let Some(area_id) = campaign.loaded_area_id.clone() else {
                    continue;
                };
                let rules = &campaign.database.rules;
                let (name, model_id, kind) = if let Some(m) = rules.monsters.get(definition_id) {
                    (m.name.clone(), Some(m.model_id.clone()), ActorKind::Monster)
                } else if let Some(n) = rules.npcs.get(definition_id) {
                    (n.name.clone(), n.model_id.clone(), ActorKind::Npc)
                } else {
                    continue;
                };
                let Some(model_id) = model_id else {
                    continue;
                };
                let Ok(actor_id) = ContentId::new(format!("spawned_{}", uid.as_uuid().simple()))
                else {
                    continue;
                };
                let yaw_deg = session
                    .as_ref()
                    .and_then(|s| s.0.actor(*uid))
                    .map_or(0.0, |a| a.yaw_rad.to_degrees());
                let spawn = AreaActorSpawn {
                    id: actor_id,
                    name: name.clone(),
                    kind,
                    model_id: model_id.clone(),
                    position: *position,
                    yaw_deg,
                    snap_to_terrain: false,
                    initial_animation: AnimationAction::Idle,
                    equipment: BTreeMap::new(),
                    ai_profile: acrux_domain::ai::AiProfile::default(),
                    waypoints: Vec::new(),
                    triggers: Vec::new(),
                    definition_id: Some(definition_id.clone()),
                };
                let root = spawn_area_actor(
                    &mut commands,
                    &area_id,
                    &spawn,
                    &terrain,
                    &model_db,
                    &mut model_visuals,
                );
                let half_extents = model_db
                    .0
                    .get(&model_id)
                    .and_then(|m| spec_half_extents(&m.collider))
                    .unwrap_or(Vec3::splat(0.35));
                commands.entity(root).insert((
                    InteractableEntity {
                        uid: *uid,
                        name,
                        kind: kind.into(),
                        half_extents,
                    },
                    AuthoredIdle(AnimationAction::Idle),
                ));
            }
            ScriptNotice::ActorDespawned { uid } => {
                if let Some(targets) = screen_targets.as_deref_mut() {
                    targets.npcs.remove(uid);
                }
                for (entity, prop) in &visuals {
                    if prop.uid == *uid {
                        commands.entity(entity).try_despawn();
                    }
                }
            }
            ScriptNotice::Bark { .. }
            | ScriptNotice::CompanionApprovalChanged { .. }
            | ScriptNotice::ServiceRequested { .. }
            | ScriptNotice::Failed { .. } => {}
        }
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
    host: HostWorld,
    screens: Option<Res<crate::screens::ScreenState>>,
) {
    // The world waits behind the title screen and the pause menu.
    let on_title = screens.as_ref().is_some_and(|s| s.time_frozen());
    let advance = GameCommand::Advance {
        delta_secs: time.delta_secs(),
    };
    host.with_world(|world| {
        let advancing = (!on_title).then_some(advance);
        for command in incoming.read().map(|c| c.0.clone()).chain(advancing) {
            for event in session.0.step_with_world(command, world) {
                log_event(&mut log, &session, &event);
                outgoing.write(SimEvent(event));
            }
        }
    });
}

#[allow(clippy::type_complexity)]
fn sync_avatars(
    time: Res<Time>,
    session: Res<GameSession>,
    settings: Res<ClientSettings>,
    mut events: MessageReader<SimEvent>,
    mut commands: Commands,
    mut avatars: Query<(
        Entity,
        &PartyAvatar,
        &mut Transform,
        &mut AvatarAnimationState,
        Option<&mut InteractingTimer>,
        Has<CombatPose>,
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

    for (entity, avatar, mut transform, mut animation, timer, posed) in &mut avatars {
        let Some(member) = members.get(&avatar.uid) else {
            continue;
        };
        transform.translation = Vec3::from_array(member.position.to_array());
        transform.rotation = transform
            .rotation
            .slerp(Quat::from_rotation_y(member.yaw_rad), blend);

        if posed {
            continue;
        }
        if interacting.contains(&avatar.uid) {
            commands
                .entity(entity)
                .insert(InteractingTimer(INTERACT_ANIMATION_SECS));
            animation.request(AnimationAction::Interact, 0.1);
            continue;
        }
        let standing = if session.0.combat_active() {
            AnimationAction::CombatIdle
        } else {
            AnimationAction::Idle
        };
        let gait = gait_animation(
            session.0.speed_of(avatar.uid),
            settings.0.controls.walk_speed_mps,
            settings.0.controls.run_speed_mps,
            standing,
        );
        let moving = gait.0 != standing;
        if let Some(mut timer) = timer {
            timer.0 -= time.delta_secs();
            if timer.0 > 0.0 && !moving {
                continue;
            }
            commands.entity(entity).remove::<InteractingTimer>();
        }
        apply_animation(&mut animation, gait);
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
                    (setup_area_session, run_simulation, apply_script_notices)
                        .chain()
                        .in_set(AcruxSet::Simulate),
                    (sync_crowd_agents, sync_avatars, sync_actors)
                        .chain()
                        .in_set(AcruxSet::Sync),
                    (
                        apply_door_events,
                        sync_world_focus,
                        remove_defeated_monsters,
                        sync_body_visuals,
                        sync_equipment_models,
                    )
                        .in_set(AcruxSet::Sync),
                    start_combat_poses
                        .before(sync_avatars)
                        .before(sync_actors)
                        .before(remove_defeated_monsters)
                        .in_set(AcruxSet::Sync),
                    (lay_down_bodies, expire_combat_poses)
                        .chain()
                        .in_set(AcruxSet::Sync),
                ),
            );
    }
}
