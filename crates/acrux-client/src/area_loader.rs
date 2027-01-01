// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Campaign area loading plugin spawning outdoor terrain or WFC `.glb` dungeons,
//! static structures, lights, triggers, waypoints, and animated `.glb` actors.

use crate::gltf_avatar::{
    AvatarAnimationState, AvatarEquipment, ModelDatabaseResource, collider_from_spec,
    spec_half_extents,
};
use crate::grass::GrassWindSettings;
use crate::procedural_models::{
    ModelVisualParams, attach_actor_visual, attach_model_visual, stable_variant_seed,
};
use crate::session::{Occluder, WorldLayer};
use crate::sky::SkyClock;
use crate::terrain_render::{ActiveTerrainState, TerrainChunkEntity};
use crate::wind::WindSettings;
use acrux_domain::areas::{
    AreaActorSpawn, AreaDefinition, AreaGenerator, AreaLightDef, AreaLightKind, AreaTriggerDef,
    AreaWaypointDef, PlacedStructure, TerrainStamp, TriggerShape,
};
use acrux_domain::interaction::{InteractableDef, PropKind};
use acrux_domain::models::{ColliderSpec, EquipmentSocket, ModelAssetDef};
use acrux_domain::procedural::ProceduralModelSpec;
use acrux_domain::scripting::ScriptBindings;
use acrux_domain::stronghold::StrongholdDefinition;
use acrux_domain::types::{ContentId, GameTime};
use acrux_sdk::ContentDatabase;
use acrux_terrain::{BuildingSiteFootprint, ProcLod, TerrainError, WfcError, generate_wfc_dungeon};
use avian3d::prelude::{CollisionLayers, LayerMask, RigidBody};
use bevy::prelude::*;
use std::collections::BTreeMap;
use thiserror::Error;

/// Errors returned when loading an [`AreaDefinition`] into the Bevy ECS world.
#[derive(Error, Debug)]
pub enum AreaLoadError {
    /// Requested area ID does not exist in the loaded [`ContentDatabase`].
    #[error("Area '{0}' not found in campaign")]
    AreaNotFound(ContentId),
    /// Outdoor terrain initialization failed.
    #[error("Terrain initialization error: {0}")]
    Terrain(#[from] TerrainError),
    /// WFC dungeon solver failed.
    #[error("WFC dungeon generation error: {0}")]
    Wfc(#[from] WfcError),
}

/// Resource holding the loaded campaign database and requested active area ID.
#[derive(Resource, Debug, Clone)]
pub struct ActiveCampaign {
    /// Loaded campaign content database (`models.ron`, `areas/*.ron`, `config.ron`).
    pub database: ContentDatabase,
    /// Target area ID that should be active in the world.
    pub active_area_id: ContentId,
    /// Area ID most recently spawned into the world.
    pub loaded_area_id: Option<ContentId>,
    /// Optional streaming radius override for outdoor terrain (`1` = `3x3`, `2` = `5x5`).
    pub stream_radius_override: Option<u32>,
}

impl ActiveCampaign {
    /// Creates an [`ActiveCampaign`] targeting `area_id` (or the campaign's starting area).
    ///
    /// # Errors
    ///
    /// Returns [`AreaLoadError::AreaNotFound`] if the requested area does not exist.
    pub fn new(
        database: ContentDatabase,
        area_id: Option<ContentId>,
        stream_radius_override: Option<u32>,
    ) -> Result<Self, AreaLoadError> {
        let target = area_id.unwrap_or_else(|| database.metadata.starting_area.clone());
        if !database.areas.contains_key(&target) {
            return Err(AreaLoadError::AreaNotFound(target));
        }
        Ok(Self {
            database,
            active_area_id: target,
            loaded_area_id: None,
            stream_radius_override,
        })
    }

    /// Switches the active area to `area_id`, triggering a reload on the next update.
    ///
    /// # Errors
    ///
    /// Returns [`AreaLoadError::AreaNotFound`] if `area_id` is not in the campaign.
    pub fn request_area(&mut self, area_id: ContentId) -> Result<(), AreaLoadError> {
        if !self.database.areas.contains_key(&area_id) {
            return Err(AreaLoadError::AreaNotFound(area_id));
        }
        self.active_area_id = area_id;
        Ok(())
    }
}

/// Marker component attached to all root entities spawned for the active area.
#[derive(Component, Debug, Clone)]
pub struct AreaEntity {
    /// Area identifier owning this entity.
    pub area_id: ContentId,
}

/// Component attached to every WFC dungeon `.glb` architectural kit entity.
#[derive(Component, Debug, Clone)]
pub struct WfcPieceEntity {
    /// Kit piece identifier from `DungeonWfcConfig::kit_registry`.
    pub piece_id: ContentId,
    /// Model identifier from `models.ron`.
    pub model_id: ContentId,
    /// 3D grid coordinate `[x, y, z]`.
    pub grid_pos: [u32; 3],
    /// Quarter-turn rotation steps (`0..4`).
    pub rotation_steps: u8,
}

/// Component attached to static authored `.glb` structures placed in an area.
#[derive(Component, Debug, Clone)]
pub struct AreaStructureEntity {
    /// Placement identifier.
    pub structure_id: ContentId,
    /// Model identifier from `models.ron`.
    pub model_id: ContentId,
}

/// Component attached to animated `.glb` characters or creatures spawned in an area.
#[derive(Component, Debug, Clone)]
pub struct AreaActorEntity {
    /// Spawn identifier.
    pub actor_id: ContentId,
    /// Display name.
    pub name: String,
}

/// Component attached to authored doors, containers, and ground items.
#[derive(Component, Debug, Clone)]
pub struct AreaInteractableEntity {
    /// [`InteractableDef::id`] within the area.
    pub def_id: ContentId,
}

/// Component representing a spatial trigger volume defined in `AreaDefinition`.
#[derive(Component, Debug, Clone)]
pub struct AreaTriggerEntity {
    /// Trigger identifier.
    pub trigger_id: ContentId,
    /// Volume geometry.
    pub shape: TriggerShape,
    /// Script hooks bound to the trigger.
    pub scripts: ScriptBindings,
}

/// Component representing an authored navigation or spawn waypoint.
#[derive(Component, Debug, Clone)]
pub struct AreaWaypointEntity {
    /// Waypoint identifier.
    pub waypoint_id: ContentId,
    /// Authorial tags.
    pub tags: Vec<String>,
}

/// Marker component on the outdoor water plane spawned from a [`TerrainStamp::WaterLevel`].
#[derive(Component, Debug, Clone, Copy)]
pub struct AreaWaterPlane {
    /// Water surface elevation in meters.
    pub elevation: f32,
}

fn spawn_placed_structure(
    commands: &mut Commands,
    area_id: &ContentId,
    structure: &PlacedStructure,
    terrain: &ActiveTerrainState,
    model_db: &ModelDatabaseResource,
    visuals: &mut ModelVisualParams<'_>,
) {
    let mut pos = Vec3::from_array(structure.position.to_array());
    if structure.snap_to_terrain
        && let Some(ref sampler) = terrain.sampler
    {
        pos.y = sampler.sample_height(pos.x, pos.z);
    }

    let mut entity_cmd = commands.spawn((
        AreaEntity {
            area_id: area_id.clone(),
        },
        AreaStructureEntity {
            structure_id: structure.id.clone(),
            model_id: structure.model_id.clone(),
        },
        Transform {
            translation: pos,
            rotation: Quat::from_rotation_y(structure.yaw_deg.to_radians()),
            scale: Vec3::from_array(structure.scale),
        },
        Visibility::default(),
        RigidBody::Static,
    ));

    let Some(model_def) = model_db.0.get(&structure.model_id) else {
        return;
    };
    if let Some(col) = collider_from_spec(&model_def.collider) {
        entity_cmd.insert(col);
    }
    if let Some(half_extents) = spec_half_extents(&model_def.collider) {
        entity_cmd.insert(Occluder { half_extents });
    }
    let root = entity_cmd.id();
    let variant_seed = stable_variant_seed(structure.id.as_str(), 0);
    attach_model_visual(
        commands,
        root,
        model_def,
        variant_seed,
        ProcLod::Lod0,
        visuals,
    );
}

fn spawn_area_light(commands: &mut Commands, area_id: &ContentId, light: &AreaLightDef) {
    let color = Color::srgb(light.color[0], light.color[1], light.color[2]);
    match light.kind {
        AreaLightKind::Point { intensity, range } => {
            commands.spawn((
                AreaEntity {
                    area_id: area_id.clone(),
                },
                PointLight {
                    color,
                    intensity,
                    range,
                    shadow_maps_enabled: light.shadows_enabled,
                    ..default()
                },
                Transform::from_translation(Vec3::from_array(light.position.to_array())),
            ));
        }
        AreaLightKind::Directional {
            illuminance,
            direction,
        } => {
            let dir = Vec3::from_array(direction).normalize_or(Vec3::NEG_Y);
            commands.spawn((
                AreaEntity {
                    area_id: area_id.clone(),
                },
                DirectionalLight {
                    color,
                    illuminance,
                    shadow_maps_enabled: light.shadows_enabled,
                    ..default()
                },
                Transform::from_translation(Vec3::from_array(light.position.to_array()))
                    .looking_to(dir, Vec3::Y),
            ));
        }
    }
}

fn spawn_area_trigger(commands: &mut Commands, area_id: &ContentId, trigger: &AreaTriggerDef) {
    commands.spawn((
        AreaEntity {
            area_id: area_id.clone(),
        },
        AreaTriggerEntity {
            trigger_id: trigger.id.clone(),
            shape: trigger.shape.clone(),
            scripts: trigger.scripts.clone(),
        },
        Transform::from_translation(Vec3::from_array(trigger.position.to_array())),
    ));
}

fn spawn_area_waypoint(commands: &mut Commands, area_id: &ContentId, waypoint: &AreaWaypointDef) {
    commands.spawn((
        AreaEntity {
            area_id: area_id.clone(),
        },
        AreaWaypointEntity {
            waypoint_id: waypoint.id.clone(),
            tags: waypoint.tags.clone(),
        },
        Transform {
            translation: Vec3::from_array(waypoint.position.to_array()),
            rotation: Quat::from_rotation_y(waypoint.yaw_deg.to_radians()),
            scale: Vec3::ONE,
        },
    ));
}

pub(crate) fn spawn_area_actor(
    commands: &mut Commands,
    area_id: &ContentId,
    actor: &AreaActorSpawn,
    terrain: &ActiveTerrainState,
    model_db: &ModelDatabaseResource,
    visuals: &mut ModelVisualParams<'_>,
) -> Entity {
    let mut pos = Vec3::from_array(actor.position.to_array());
    if actor.snap_to_terrain
        && let Some(ref sampler) = terrain.sampler
    {
        pos.y = sampler.sample_height(pos.x, pos.z);
    }

    let equipped: BTreeMap<EquipmentSocket, ContentId> = actor
        .equipment
        .iter()
        .map(|(k, v)| (EquipmentSocket::from_key(k), v.clone()))
        .collect();

    let mut anim_state = AvatarAnimationState::default();
    anim_state.request(actor.initial_animation, 0.2);

    let mut cmd = commands.spawn((
        AreaEntity {
            area_id: area_id.clone(),
        },
        AreaActorEntity {
            actor_id: actor.id.clone(),
            name: actor.name.clone(),
        },
        Name::new(actor.name.clone()),
        Transform {
            translation: pos,
            rotation: Quat::from_rotation_y(actor.yaw_deg.to_radians()),
            scale: Vec3::ONE,
        },
        Visibility::default(),
        anim_state,
        AvatarEquipment {
            equipped,
            attached_entities: BTreeMap::new(),
        },
    ));

    let Some(model_def) = model_db.0.get(&actor.model_id) else {
        return cmd.id();
    };
    if let Some(col) = collider_from_spec(&model_def.collider) {
        cmd.insert((col, CollisionLayers::new(WorldLayer::Actor, LayerMask::ALL)));
    }
    let root = cmd.id();
    let variant_seed = stable_variant_seed(actor.id.as_str(), 0);
    attach_actor_visual(
        commands,
        root,
        model_def,
        variant_seed,
        ProcLod::Lod0,
        visuals,
    );
    root
}

fn spawn_area_interactable(
    commands: &mut Commands,
    area_id: &ContentId,
    def: &InteractableDef,
    terrain: &ActiveTerrainState,
    model_db: &ModelDatabaseResource,
    visuals: &mut ModelVisualParams<'_>,
) {
    let mut pos = Vec3::from_array(def.position.to_array());
    if def.snap_to_terrain
        && let Some(ref sampler) = terrain.sampler
    {
        pos.y = sampler.sample_height(pos.x, pos.z);
    }

    let mut cmd = commands.spawn((
        AreaEntity {
            area_id: area_id.clone(),
        },
        AreaInteractableEntity {
            def_id: def.id.clone(),
        },
        Name::new(def.name.clone()),
        Transform::from_translation(pos)
            .with_rotation(Quat::from_rotation_y(def.yaw_deg.to_radians())),
        Visibility::default(),
        RigidBody::Static,
    ));

    let Some(model_def) = model_db.0.get(&def.model_id) else {
        return;
    };
    if let Some(col) = collider_from_spec(&model_def.collider) {
        cmd.insert(col);
    }
    // Doors are wall-sized, so the tactical camera must be able to cut them away.
    if def.kind == PropKind::Door
        && let Some(half_extents) = spec_half_extents(&model_def.collider)
    {
        cmd.insert(Occluder { half_extents });
    }
    let root = cmd.id();
    let variant_seed = stable_variant_seed(def.id.as_str(), 0);
    attach_model_visual(
        commands,
        root,
        model_def,
        variant_seed,
        ProcLod::Lod0,
        visuals,
    );
}

fn spawn_water_planes(
    commands: &mut Commands,
    area_id: &ContentId,
    stamps: &[TerrainStamp],
    meshes: Option<&mut Assets<Mesh>>,
    materials: Option<&mut Assets<StandardMaterial>>,
) {
    let mut meshes = meshes;
    let mut materials = materials;

    for stamp in stamps {
        let TerrainStamp::WaterLevel { elevation, bounds } = *stamp else {
            continue;
        };
        let (cx, cz, sx, sz) = match bounds {
            Some([min_x, min_z, max_x, max_z]) => (
                0.5 * (min_x + max_x),
                0.5 * (min_z + max_z),
                (max_x - min_x).max(4.0),
                (max_z - min_z).max(4.0),
            ),
            None => (0.0, 0.0, 128.0, 128.0),
        };

        let mut cmd = commands.spawn((
            AreaEntity {
                area_id: area_id.clone(),
            },
            AreaWaterPlane { elevation },
            Transform::from_xyz(cx, elevation, cz),
            Visibility::default(),
        ));

        if let (Some(mesh_assets), Some(mat_assets)) =
            (meshes.as_deref_mut(), materials.as_deref_mut())
        {
            let plane = mesh_assets.add(Plane3d::default().mesh().size(sx, sz));
            let mat = mat_assets.add(StandardMaterial {
                base_color: Color::srgba(0.10, 0.34, 0.52, 0.72),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.12,
                reflectance: 0.65,
                ..default()
            });
            cmd.insert((Mesh3d(plane), MeshMaterial3d(mat)));
        }
    }
}

fn building_footprint_for_model(def: &ModelAssetDef, scale: [f32; 3]) -> Option<[f32; 2]> {
    let eff = def.effective_scale();
    let (hx, hz) = if let ColliderSpec::Cuboid { half_extents } = def.collider {
        if !def.collider.has_valid_dimensions() {
            return None;
        }
        (half_extents[0], half_extents[2])
    } else if let Some(ProceduralModelSpec::Building(ref b)) = def.procedural {
        (b.footprint_m[0] * 0.5, b.footprint_m[1] * 0.5)
    } else {
        return None;
    };
    Some([
        (hx * eff[0] * scale[0]).abs(),
        (hz * eff[2] * scale[2]).abs(),
    ])
}

fn collect_building_sites(
    area: &AreaDefinition,
    model_db: &ModelDatabaseResource,
    stronghold: Option<&StrongholdDefinition>,
) -> Vec<BuildingSiteFootprint> {
    let mut sites = Vec::new();
    for structure in &area.placed_structures {
        if let Some(def) = model_db.0.get(&structure.model_id)
            && let Some(half_extents) = building_footprint_for_model(def, structure.scale)
        {
            sites.push(BuildingSiteFootprint {
                center: [structure.position.x(), structure.position.z()],
                half_extents,
                yaw_deg: structure.yaw_deg,
            });
        }
    }
    if let Some(sh) = stronghold
        && sh.hub_area == area.id
    {
        for slot in &sh.building_slots {
            if let Some(def) = model_db.0.get(slot.model_at(0))
                && let Some(half_extents) = building_footprint_for_model(def, [1.0, 1.0, 1.0])
            {
                sites.push(BuildingSiteFootprint {
                    center: [slot.position.x(), slot.position.z()],
                    half_extents,
                    yaw_deg: slot.yaw_deg,
                });
            }
        }
    }
    sites
}

/// System that detects active area changes in [`ActiveCampaign`] and materializes the
/// complete outdoor or WFC dungeon area in the Bevy ECS world.
#[allow(clippy::too_many_arguments)]
pub fn sync_active_area(
    mut commands: Commands,
    mut campaign: Option<ResMut<ActiveCampaign>>,
    existing_area_entities: Query<Entity, With<AreaEntity>>,
    existing_chunks: Query<Entity, With<TerrainChunkEntity>>,
    mut terrain: ResMut<ActiveTerrainState>,
    mut model_db: ResMut<ModelDatabaseResource>,
    mut sky_clock: ResMut<SkyClock>,
    mut wind: ResMut<WindSettings>,
    mut grass_wind: ResMut<GrassWindSettings>,
    mut visuals: ModelVisualParams,
) {
    let Some(ref mut active_campaign) = campaign else {
        return;
    };
    if active_campaign.loaded_area_id.as_ref() == Some(&active_campaign.active_area_id) {
        return;
    }

    let target_id = active_campaign.active_area_id.clone();
    let Some(area) = active_campaign.database.area(&target_id).cloned() else {
        tracing::error!("Requested area '{}' not found in campaign", target_id);
        return;
    };

    // Despawn all entities from the previously loaded area and terrain chunks.
    for entity in &existing_area_entities {
        commands.entity(entity).despawn();
    }
    for chunk_entity in &existing_chunks {
        commands.entity(chunk_entity).despawn();
    }
    terrain.clear();
    visuals.proc_cache.clear_area_materials();
    visuals.proc_cache.campaign_root = Some(active_campaign.database.campaign_root.clone());

    model_db.0 = active_campaign.database.models.clone();
    sky_clock.is_outdoor = area.is_outdoor;
    sky_clock.time = GameTime {
        day: 1,
        hour: active_campaign.database.config.initial_hour,
        minute: 0,
        second: 0,
    };

    let stream_override = active_campaign
        .stream_radius_override
        .or(Some(active_campaign.database.config.terrain_stream_radius));

    match &area.generator {
        AreaGenerator::Outdoor(outdoor_cfg) => {
            sky_clock.config = outdoor_cfg.sky.clone();
            wind.apply_wind_config(&outdoor_cfg.wind);
            grass_wind.apply_grass_config(&outdoor_cfg.grass);
            visuals.tree_settings.apply_tree_config(&outdoor_cfg.trees);
            visuals
                .building_settings
                .apply_building_config(&outdoor_cfg.buildings);
            if !active_campaign.database.config.enable_grass_instancing {
                grass_wind.enabled = false;
            }

            let building_sites = collect_building_sites(
                &area,
                &model_db,
                active_campaign.database.rules.stronghold.as_ref(),
            );
            if let Err(err) = terrain.configure_outdoor(
                area.id.clone(),
                outdoor_cfg.clone(),
                stream_override,
                building_sites,
            ) {
                tracing::error!("Failed to configure outdoor terrain '{}': {err}", area.id);
                return;
            }
            if !active_campaign.database.config.enable_grass_instancing {
                terrain.grass_config.enabled = false;
            }

            spawn_water_planes(
                &mut commands,
                &area.id,
                &outdoor_cfg.stamps,
                visuals.meshes.as_deref_mut(),
                visuals.standard_materials.as_deref_mut(),
            );
        }
        AreaGenerator::DungeonWfc(wfc_cfg) => {
            wind.disable();
            grass_wind.enabled = false;
            visuals.tree_settings.disable();
            visuals.building_settings.disable();
            let layout = match generate_wfc_dungeon(wfc_cfg) {
                Ok(l) => l,
                Err(err) => {
                    tracing::error!("Failed to generate WFC dungeon '{}': {err}", area.id);
                    return;
                }
            };

            for piece in &layout.pieces {
                let mut cmd = commands.spawn((
                    AreaEntity {
                        area_id: area.id.clone(),
                    },
                    WfcPieceEntity {
                        piece_id: piece.piece_id.clone(),
                        model_id: piece.model_id.clone(),
                        grid_pos: piece.grid_pos,
                        rotation_steps: piece.rotation_steps,
                    },
                    Transform {
                        translation: Vec3::from_array(piece.world_pos),
                        rotation: Quat::from_rotation_y(piece.rotation_y_rad),
                        scale: Vec3::ONE,
                    },
                    Visibility::default(),
                    RigidBody::Static,
                ));

                if let Some(model_def) = model_db.0.get(&piece.model_id) {
                    if let Some(col) = collider_from_spec(&model_def.collider) {
                        cmd.insert(col);
                    }
                    if let Some(half_extents) = spec_half_extents(&model_def.collider) {
                        cmd.insert(Occluder { half_extents });
                    }
                    let root = cmd.id();
                    let grid_salt = (u64::from(piece.grid_pos[0]) << 42)
                        ^ (u64::from(piece.grid_pos[1]) << 21)
                        ^ u64::from(piece.grid_pos[2]);
                    let variant_seed = stable_variant_seed(piece.piece_id.as_str(), grid_salt);
                    attach_model_visual(
                        &mut commands,
                        root,
                        model_def,
                        variant_seed,
                        ProcLod::Lod0,
                        &mut visuals,
                    );
                }
            }
        }
    }

    spawn_common_area_content(&mut commands, &area, &terrain, &model_db, &mut visuals);

    active_campaign.loaded_area_id = Some(target_id);
}

fn spawn_common_area_content(
    commands: &mut Commands,
    area: &AreaDefinition,
    terrain: &ActiveTerrainState,
    model_db: &ModelDatabaseResource,
    visuals: &mut ModelVisualParams<'_>,
) {
    for structure in &area.placed_structures {
        spawn_placed_structure(commands, &area.id, structure, terrain, model_db, visuals);
    }
    for light in &area.lights {
        spawn_area_light(commands, &area.id, light);
    }
    for trigger in &area.triggers {
        spawn_area_trigger(commands, &area.id, trigger);
    }
    for waypoint in &area.waypoints {
        spawn_area_waypoint(commands, &area.id, waypoint);
    }
    for interactable in &area.interactables {
        spawn_area_interactable(commands, &area.id, interactable, terrain, model_db, visuals);
    }
    for actor in &area.actors {
        spawn_area_actor(commands, &area.id, actor, terrain, model_db, visuals);
    }
}

/// Plugin registering campaign area loading and switching (`Outdoor` and `DungeonWfc`).
///
/// Safe under headless [`MinimalPlugins`] tests.
pub struct AreaLoaderPlugin;

impl Plugin for AreaLoaderPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            sync_active_area.before(crate::terrain_render::stream_terrain_chunks),
        );
    }
}
