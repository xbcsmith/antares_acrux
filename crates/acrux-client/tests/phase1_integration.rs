// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! End-to-end Phase 1 integration tests loading both the outdoor heightmap area
//! and the WFC `.glb` dungeon area from `data/test_campaign`.

use acrux_client::AcruxPhase1Plugin;
use acrux_client::area_loader::{
    ActiveCampaign, AreaActorEntity, AreaInteractableEntity, AreaStructureEntity,
    AreaTriggerEntity, AreaWaterPlane, AreaWaypointEntity, WfcPieceEntity,
};
use acrux_client::gltf_avatar::{AvatarAnimationState, AvatarEquipment, AvatarRig};
use acrux_client::sky::SkyClock;
use acrux_client::terrain_render::{
    TerrainChunkEntity, TerrainFocus, TerrainGrassEntity, TerrainScatterProp,
};
use acrux_domain::areas::AreaGenerator;
use acrux_domain::models::{AnimationAction, EquipmentSocket};
use acrux_domain::types::ContentId;
use acrux_sdk::{ContentDatabase, Validator};
use acrux_terrain::{
    ChunkCoord, LodLevel, TerrainSampler, generate_chunk_scatter, generate_wfc_dungeon,
};
use avian3d::prelude::Collider;
use bevy::prelude::*;
use std::path::PathBuf;

fn test_campaign_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("data/test_campaign")
}

#[test]
fn test_client_loads_outdoor_meadow_and_switches_to_dungeon_crypt() {
    let root = test_campaign_path();
    let Ok(db) = ContentDatabase::load_campaign(&root) else {
        panic!("data/test_campaign must load cleanly");
    };
    let findings = Validator::new(&db).validate_all();
    assert!(
        !Validator::has_errors(&findings),
        "test_campaign validation findings: {findings:?}"
    );

    let Ok(outdoor_id) = ContentId::new("outdoor_meadow") else {
        panic!("valid id");
    };
    let Ok(dungeon_id) = ContentId::new("dungeon_crypt") else {
        panic!("valid id");
    };
    let Ok(active_campaign) = ActiveCampaign::new(db, Some(outdoor_id), Some(1)) else {
        panic!("outdoor_meadow must exist");
    };

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(active_campaign);
    app.add_plugins(AcruxPhase1Plugin);
    app.world_mut()
        .spawn((TerrainFocus, Transform::from_xyz(0.0, 2.5, 0.0)));

    app.update();
    app.update();

    // Verify 3x3 chunked heightmap streaming with avian3d colliders, grass, and `.glb` scatter.
    let chunk_count = app
        .world_mut()
        .query::<(&TerrainChunkEntity, &Collider)>()
        .iter(app.world())
        .count();
    assert_eq!(
        chunk_count, 9,
        "expected 3x3 = 9 terrain chunks with colliders"
    );

    let grass_batches = app
        .world_mut()
        .query::<&TerrainGrassEntity>()
        .iter(app.world())
        .count();
    assert!(
        grass_batches > 0,
        "expected GPU grass batches on outdoor chunks"
    );

    let scatter_count = app
        .world_mut()
        .query::<&TerrainScatterProp>()
        .iter(app.world())
        .count();
    assert!(
        scatter_count > 0,
        "expected Poisson-disc .glb scatter props"
    );

    let structure_count = app
        .world_mut()
        .query::<&AreaStructureEntity>()
        .iter(app.world())
        .count();
    assert_eq!(structure_count, 2, "expected 2 placed ruin pillars");

    let water_count = app
        .world_mut()
        .query::<&AreaWaterPlane>()
        .iter(app.world())
        .count();
    assert_eq!(
        water_count, 1,
        "expected 1 water plane from WaterLevel stamp"
    );

    let triggers = app
        .world_mut()
        .query::<&AreaTriggerEntity>()
        .iter(app.world())
        .count();
    let waypoints = app
        .world_mut()
        .query::<&AreaWaypointEntity>()
        .iter(app.world())
        .count();
    assert!(triggers >= 1);
    assert!(waypoints >= 1);

    // Verify the animated NPC and monster actors with rigs, animation state, and
    // socketed equipment. The party replaces the old static hero actor.
    let mut actor_query = app.world_mut().query::<(
        &AreaActorEntity,
        &AvatarRig,
        &AvatarAnimationState,
        &AvatarEquipment,
        &Collider,
    )>();
    let mut actors: Vec<_> = actor_query.iter(app.world()).collect();
    actors.sort_by(|a, b| a.0.actor_id.cmp(&b.0.actor_id));
    let ids: Vec<&str> = actors.iter().map(|a| a.0.actor_id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "elder_maren",
            "hill_prowler",
            "hill_scout",
            "meadow_goblin",
            "meadow_wayfarer",
            "vendor_innkeeper",
            "vendor_priest",
            "vendor_smith",
            "vendor_trainer"
        ]
    );
    assert!(actors.iter().all(|a| a.2.desired == AnimationAction::Idle));
    let goblin = actors[3].3;
    assert!(goblin.equipped.contains_key(&EquipmentSocket::HandR));
    assert!(goblin.equipped.contains_key(&EquipmentSocket::HandL));
    assert!(goblin.equipped.contains_key(&EquipmentSocket::Head));
    assert_eq!(interactable_ids(&mut app).len(), 3);
    assert!(app.world().resource::<SkyClock>().is_outdoor);

    // Switch live to WFC dungeon area `dungeon_crypt`.
    let req_res = app
        .world_mut()
        .resource_mut::<ActiveCampaign>()
        .request_area(dungeon_id);
    assert!(req_res.is_ok());

    app.update();
    app.update();

    let post_chunks = app
        .world_mut()
        .query::<&TerrainChunkEntity>()
        .iter(app.world())
        .count();
    assert_eq!(
        post_chunks, 0,
        "outdoor chunks must despawn when entering dungeon"
    );
    assert!(!app.world().resource::<SkyClock>().is_outdoor);

    let wfc_pieces: Vec<(ContentId, [u32; 3])> = app
        .world_mut()
        .query::<(&WfcPieceEntity, &Collider)>()
        .iter(app.world())
        .map(|(p, _)| (p.piece_id.clone(), p.grid_pos))
        .collect();
    assert_eq!(
        wfc_pieces.len(),
        25,
        "expected 5x1x5 = 25 WFC .glb pieces with colliders"
    );
    assert!(
        wfc_pieces
            .iter()
            .any(|(id, pos)| *pos == [2, 0, 2] && id.as_str() == "crypt_floor"),
        "pinned entrance_foyer cell at (2, 0, 2) must remain crypt_floor"
    );

    let mut dungeon_actors: Vec<(String, AnimationAction)> = app
        .world_mut()
        .query::<(&AreaActorEntity, &AvatarAnimationState)>()
        .iter(app.world())
        .map(|(a, s)| (a.actor_id.to_string(), s.desired))
        .collect();
    dungeon_actors.sort();
    assert_eq!(
        dungeon_actors,
        [
            ("crypt_keeper".to_string(), AnimationAction::Idle),
            ("crypt_wight".to_string(), AnimationAction::CombatIdle),
        ]
    );
    assert_eq!(
        interactable_ids(&mut app),
        [
            "chamber_door",
            "foyer_lever",
            "lost_blade",
            "offering_chest",
            "sealed_door"
        ]
    );
}

fn interactable_ids(app: &mut App) -> Vec<String> {
    let mut ids: Vec<String> = app
        .world_mut()
        .query::<&AreaInteractableEntity>()
        .iter(app.world())
        .map(|i| i.def_id.to_string())
        .collect();
    ids.sort();
    ids
}

#[test]
fn test_campaign_dungeon_objects_are_walkable_in_a_straight_line_from_spawn() {
    let Ok(db) = ContentDatabase::load_campaign(&test_campaign_path()) else {
        panic!("data/test_campaign must load");
    };
    let Ok(dungeon_id) = ContentId::new("dungeon_crypt") else {
        panic!("valid id");
    };
    let Some(area) = db.area(&dungeon_id) else {
        panic!("dungeon_crypt missing");
    };
    let AreaGenerator::DungeonWfc(ref cfg) = area.generator else {
        panic!("dungeon_crypt must use DungeonWfc generator");
    };
    let Ok(layout) = generate_wfc_dungeon(cfg) else {
        panic!("WFC must succeed");
    };
    let Some(spawn) = area
        .waypoints
        .iter()
        .find(|w| w.tags.iter().any(|t| t == "party_spawn"))
    else {
        panic!("party_spawn waypoint missing");
    };

    // Only `crypt_floor` tiles have a floor collider.
    let on_floor = |x: f32, z: f32| {
        layout.pieces.iter().any(|p| {
            p.piece_id.as_str() == "crypt_floor"
                && (x - p.world_pos[0]).abs() <= cfg.tile_size_m / 2.0
                && (z - p.world_pos[2]).abs() <= cfg.tile_size_m / 2.0
        })
    };
    let targets = area
        .actors
        .iter()
        .map(|a| a.position)
        .chain(area.interactables.iter().map(|i| i.position));
    let [sx, sy, sz] = spawn.position.to_array();
    for target in targets {
        let [tx, ty, tz] = target.to_array();
        assert!((ty - sy).abs() < 1e-3, "{target:?} is not at floor height");
        assert!(
            (tx - sx).hypot(tz - sz) >= 3.0,
            "{target:?} crowds the spawn"
        );
        for step in 0..=100u8 {
            let t = f32::from(step) / 100.0;
            let (x, z) = (sx + (tx - sx) * t, sz + (tz - sz) * t);
            assert!(on_floor(x, z), "no floor at ({x}, {z}) toward {target:?}");
        }
    }
}

#[test]
fn test_campaign_outdoor_and_wfc_byte_identical_determinism() {
    let root = test_campaign_path();
    let Ok(db) = ContentDatabase::load_campaign(&root) else {
        panic!("data/test_campaign must load");
    };

    let Ok(outdoor_id) = ContentId::new("outdoor_meadow") else {
        panic!("valid id");
    };
    let Some(outdoor_area) = db.area(&outdoor_id) else {
        panic!("outdoor_meadow missing");
    };
    let AreaGenerator::Outdoor(ref outdoor_cfg) = outdoor_area.generator else {
        panic!("outdoor_meadow must use Outdoor generator");
    };

    let Ok(sampler_a) = TerrainSampler::new(outdoor_cfg.clone()) else {
        panic!("valid sampler A");
    };
    let Ok(sampler_b) = TerrainSampler::new(outdoor_cfg.clone()) else {
        panic!("valid sampler B");
    };

    let coord = ChunkCoord::new(0, 0);
    let mesh_a = sampler_a.generate_chunk_mesh(coord, LodLevel::Lod0);
    let mesh_b = sampler_b.generate_chunk_mesh(coord, LodLevel::Lod0);

    // Verify byte-identical floats for heights, normals, splat weights, and scatter.
    assert_eq!(mesh_a.positions.len(), mesh_b.positions.len());
    for (pa, pb) in mesh_a.positions.iter().zip(mesh_b.positions.iter()) {
        assert_eq!(pa[0].to_bits(), pb[0].to_bits());
        assert_eq!(pa[1].to_bits(), pb[1].to_bits());
        assert_eq!(pa[2].to_bits(), pb[2].to_bits());
    }
    for (na, nb) in mesh_a.normals.iter().zip(mesh_b.normals.iter()) {
        assert_eq!(na[0].to_bits(), nb[0].to_bits());
        assert_eq!(na[1].to_bits(), nb[1].to_bits());
        assert_eq!(na[2].to_bits(), nb[2].to_bits());
    }

    let scatter_a = generate_chunk_scatter(&sampler_a, coord);
    let scatter_b = generate_chunk_scatter(&sampler_b, coord);
    assert_eq!(scatter_a.len(), scatter_b.len());
    assert!(!scatter_a.is_empty());
    for (sa, sb) in scatter_a.iter().zip(scatter_b.iter()) {
        assert_eq!(sa.model_id, sb.model_id);
        assert_eq!(sa.variant_seed, sb.variant_seed);
        assert_eq!(sa.position[0].to_bits(), sb.position[0].to_bits());
        assert_eq!(sa.position[1].to_bits(), sb.position[1].to_bits());
        assert_eq!(sa.position[2].to_bits(), sb.position[2].to_bits());
        assert_eq!(sa.rotation_y.to_bits(), sb.rotation_y.to_bits());
        assert_eq!(sa.scale.to_bits(), sb.scale.to_bits());
    }

    // Verify WFC dungeon determinism on `dungeon_crypt`.
    let Ok(dungeon_id) = ContentId::new("dungeon_crypt") else {
        panic!("valid id");
    };
    let Some(dungeon_area) = db.area(&dungeon_id) else {
        panic!("dungeon_crypt missing");
    };
    let AreaGenerator::DungeonWfc(ref wfc_cfg) = dungeon_area.generator else {
        panic!("dungeon_crypt must use DungeonWfc generator");
    };

    let Ok(layout_a) = generate_wfc_dungeon(wfc_cfg) else {
        panic!("WFC A must succeed");
    };
    let Ok(layout_b) = generate_wfc_dungeon(wfc_cfg) else {
        panic!("WFC B must succeed");
    };
    assert_eq!(layout_a, layout_b);
}
