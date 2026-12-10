// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The stronghold in the 3D world: building models in the hub area, siege
//! attacker visuals, and avatars following changes to the party roster.
//!
//! Everything here mirrors the simulation. Buildings and avatars are
//! reconciled every frame rather than driven by events, so construction,
//! siege damage, benching, and loaded games all end up right.

use crate::actors::AuthoredIdle;
use crate::area_loader::{ActiveCampaign, AreaEntity, spawn_area_actor};
use crate::gltf_avatar::{
    GlbHandleCache, ModelDatabaseResource, attach_glb_model, collider_from_spec, spec_half_extents,
};
use crate::party::{PartySpawnState, spawn_avatar};
use crate::session::{
    AcruxSet, GameSession, InteractableEntity, Occluder, PartyAvatar, SimEvent, ensure_session,
};
use crate::terrain_render::ActiveTerrainState;
use acrux_domain::areas::AreaActorSpawn;
use acrux_domain::interaction::ActorKind;
use acrux_domain::models::AnimationAction;
use acrux_domain::stronghold::BuildingSlot;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::stronghold::{SiegeSpawn, StrongholdEvent};
use avian3d::prelude::RigidBody;
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// The building currently standing on a slot of the hub area.
#[derive(Component, Debug, Clone, PartialEq, Eq)]
pub struct StrongholdBuilding {
    /// Building slot.
    pub slot_id: ContentId,
    /// Built tier shown, 0 when ruined.
    pub tier: u32,
    /// Model in `models.ron`.
    pub model_id: ContentId,
}

/// Marks the visual of a monster that came with a siege.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiegeAttackerVisual;

fn spawn_building(
    commands: &mut Commands,
    area_id: &ContentId,
    slot: &BuildingSlot,
    tier: u32,
    model_db: &ModelDatabaseResource,
    asset_server: Option<&AssetServer>,
    glb_cache: &mut GlbHandleCache,
) {
    let model_id = slot.model_at(tier).clone();
    let model = model_db.0.get(&model_id);
    let mut building = commands.spawn((
        AreaEntity {
            area_id: area_id.clone(),
        },
        StrongholdBuilding {
            slot_id: slot.id.clone(),
            tier,
            model_id: model_id.clone(),
        },
        Name::new(slot.name.clone()),
        Transform::from_translation(Vec3::from_array(slot.position.to_array()))
            .with_rotation(Quat::from_rotation_y(slot.yaw_deg.to_radians())),
        Visibility::default(),
        RigidBody::Static,
    ));
    let Some(model) = model else {
        warn!("Building '{}' uses unknown model '{model_id}'", slot.id);
        return;
    };
    // The collider also drives the NavMesh: replacing it rebakes its tiles.
    if let Some(collider) = collider_from_spec(&model.collider) {
        building.insert(collider);
    }
    if let Some(half_extents) = spec_half_extents(&model.collider) {
        building.insert(Occluder { half_extents });
    }
    let root = building.id();
    if let Some(server) = asset_server {
        let scene = glb_cache.load_scene(server, &model.glb_path, model.scene_index);
        attach_glb_model(commands, root, model, scene);
    }
}

/// Keeps one building per slot in the hub area at the simulation's tier.
#[allow(clippy::too_many_arguments)]
fn sync_buildings(
    mut commands: Commands,
    campaign: Option<Res<ActiveCampaign>>,
    session: Res<GameSession>,
    model_db: Res<ModelDatabaseResource>,
    asset_server: Option<Res<AssetServer>>,
    mut glb_cache: ResMut<GlbHandleCache>,
    standing: Query<(Entity, &StrongholdBuilding)>,
) {
    let Some(campaign) = campaign else {
        return;
    };
    let Some(def) = &campaign.database.rules.stronghold else {
        return;
    };
    if campaign.loaded_area_id.as_ref() != Some(&def.hub_area) {
        return;
    }
    for slot in &def.building_slots {
        let tier = session.0.stronghold_tier(Some(&slot.id));
        let current = standing.iter().find(|(_, b)| b.slot_id == slot.id);
        if current.is_some_and(|(_, b)| b.tier == tier) {
            continue;
        }
        if let Some((entity, _)) = current {
            commands.entity(entity).despawn();
        }
        spawn_building(
            &mut commands,
            &def.hub_area,
            slot,
            tier,
            &model_db,
            asset_server.as_deref(),
            &mut glb_cache,
        );
    }
}

/// Shows siege attackers when a siege starts and removes them when it ends.
/// The simulation has already registered them under the same identifiers.
#[allow(clippy::too_many_arguments)]
fn sync_siege_visuals(
    mut commands: Commands,
    mut events: MessageReader<SimEvent>,
    campaign: Option<Res<ActiveCampaign>>,
    terrain: Res<ActiveTerrainState>,
    model_db: Res<ModelDatabaseResource>,
    asset_server: Option<Res<AssetServer>>,
    mut glb_cache: ResMut<GlbHandleCache>,
    attackers: Query<Entity, With<SiegeAttackerVisual>>,
) {
    let mut arriving: Vec<SiegeSpawn> = Vec::new();
    let mut over = false;
    for event in events.read() {
        match &event.0 {
            GameEvent::Stronghold(StrongholdEvent::SiegeStarted { attackers, .. }) => {
                arriving.clone_from(attackers);
            }
            // The fallen go with the siege; the sim has already dropped them.
            GameEvent::Stronghold(StrongholdEvent::SiegeResolved { .. }) => {
                arriving.clear();
                over = true;
            }
            _ => {}
        }
    }
    if over {
        for entity in &attackers {
            commands.entity(entity).try_despawn();
        }
    }
    let Some(campaign) = campaign else {
        return;
    };
    let Some(area_id) = campaign.loaded_area_id.clone() else {
        return;
    };
    for spawn in arriving {
        let Some(monster) = campaign.database.rules.monsters.get(&spawn.monster_id) else {
            continue;
        };
        let Ok(actor_id) = ContentId::new(format!("siege_{}", spawn.uid.as_uuid().simple())) else {
            continue;
        };
        let actor = AreaActorSpawn {
            id: actor_id,
            name: monster.name.clone(),
            kind: ActorKind::Monster,
            model_id: monster.model_id.clone(),
            position: spawn.position,
            yaw_deg: spawn.yaw_rad.to_degrees(),
            snap_to_terrain: false,
            initial_animation: AnimationAction::CombatIdle,
            equipment: BTreeMap::new(),
            ai_profile: acrux_domain::ai::AiProfile::default(),
            waypoints: Vec::new(),
            triggers: Vec::new(),
            definition_id: Some(spawn.monster_id.clone()),
        };
        let root = spawn_area_actor(
            &mut commands,
            &area_id,
            &actor,
            &terrain,
            &model_db,
            asset_server.as_deref(),
            &mut glb_cache,
        );
        let half_extents = model_db
            .0
            .get(&monster.model_id)
            .and_then(|m| spec_half_extents(&m.collider))
            .unwrap_or(Vec3::splat(0.35));
        commands.entity(root).insert((
            InteractableEntity {
                uid: spawn.uid,
                name: monster.name.clone(),
                kind: ActorKind::Monster.into(),
                half_extents,
            },
            AuthoredIdle(AnimationAction::Idle),
            SiegeAttackerVisual,
        ));
    }
}

/// Makes the avatars match the party: members who left lose theirs, newcomers
/// gain one, and slots follow the party order.
#[allow(clippy::too_many_arguments)]
fn sync_roster(
    mut commands: Commands,
    campaign: Option<Res<ActiveCampaign>>,
    spawned: Res<PartySpawnState>,
    session: Res<GameSession>,
    model_db: Res<ModelDatabaseResource>,
    asset_server: Option<Res<AssetServer>>,
    mut glb_cache: ResMut<GlbHandleCache>,
    mut avatars: Query<(Entity, &mut PartyAvatar)>,
) {
    let (Some(campaign), Some(party)) = (campaign, session.0.party()) else {
        return;
    };
    // Until the area is set up, its own party spawn is still to come.
    let Some(area_id) = &spawned.spawned_area else {
        return;
    };
    if campaign.loaded_area_id.as_ref() != Some(area_id) {
        return;
    }
    let mut shown: BTreeSet<EntityUid> = BTreeSet::new();
    for (entity, mut avatar) in &mut avatars {
        match party.members().iter().position(|m| m.uid == avatar.uid) {
            Some(slot) => {
                if avatar.slot != slot {
                    avatar.slot = slot;
                }
                shown.insert(avatar.uid);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    for (slot, member) in party.members().iter().enumerate() {
        if !shown.contains(&member.uid) {
            spawn_avatar(
                &mut commands,
                area_id,
                slot,
                member,
                &model_db,
                asset_server.as_deref(),
                &mut glb_cache,
            );
        }
    }
}

/// Stronghold presentation. Add after [`crate::AcruxPhase2Plugin`].
pub struct StrongholdVisualsPlugin;

impl Plugin for StrongholdVisualsPlugin {
    fn build(&self, app: &mut App) {
        ensure_session(app);
        app.add_systems(
            Update,
            (sync_buildings, sync_siege_visuals, sync_roster)
                .after(AcruxSet::Simulate)
                .before(AcruxSet::Sync),
        );
    }
}
