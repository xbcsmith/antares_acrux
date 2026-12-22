// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Phase 7 end to end in a headless client over the test campaign: upgrading
//! a keep building spends resources, takes game time, swaps the model in the
//! hub area, and survives save and load; benching removes the avatar; and a
//! siege puts its attackers in the world.

#![allow(clippy::expect_used)] // Integration test over checked-in fixtures.

use acrux_client::area_loader::ActiveCampaign;
use acrux_client::headless::{BAKE_TIMEOUT, headless_app, wait_for_navigation};
use acrux_client::screens::SaveDirectory;
use acrux_client::session::{GameSession, PartyAvatar, SimCommand, SimEvent};
use acrux_client::stronghold::{SiegeAttackerVisual, StrongholdBuilding};
use acrux_domain::models::{AnimationClips, ColliderSpec, ModelAssetDef, ModelSockets};
use acrux_domain::procedural::{ProceduralBuildingSpec, ProceduralModelSpec};
use acrux_domain::types::ContentId;
use acrux_nav::NavTiles;
use acrux_protocol::GameCommand;
use acrux_protocol::GameEvent;
use acrux_protocol::save::SaveCommand;
use acrux_protocol::stronghold::{SiegeOutcome, StrongholdCommand, StrongholdEvent};
use acrux_sdk::ContentDatabase;
use avian3d::prelude::{Collider, SimpleCollider};
use bevy::prelude::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Frames for a command, and any area or avatar changes, to take effect.
const SETTLE_FRAMES: u32 = 5;

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).expect("valid slug")
}

fn keep_app(save_dir: &Path) -> App {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let database = ContentDatabase::load_campaign(&root).expect("data/test_campaign loads");
    let campaign =
        ActiveCampaign::new(database, Some(id("outdoor_meadow")), Some(1)).expect("meadow exists");
    let mut app = headless_app(campaign);
    app.insert_resource(SaveDirectory(save_dir.to_path_buf()));
    assert!(
        wait_for_navigation(&mut app, BAKE_TIMEOUT),
        "NavMesh never settled"
    );
    app
}

fn settle(app: &mut App) {
    for _ in 0..SETTLE_FRAMES {
        app.update();
    }
}

fn send(app: &mut App, command: GameCommand) {
    app.world_mut().write_message(SimCommand(command));
    settle(app);
}

fn keep(app: &mut App, command: StrongholdCommand) {
    send(app, GameCommand::Stronghold(command));
}

fn pass_days(app: &mut App, days: u32) {
    app.world_mut().resource_mut::<GameSession>().0.time.day += days;
    settle(app);
}

fn bake_count(app: &App) -> u64 {
    app.world().resource::<NavTiles>().bake_count()
}

/// Baking runs on background threads, so waiting is bounded by wall-clock time.
fn wait_for_rebake(app: &mut App, before: u64) {
    let start = Instant::now();
    while bake_count(app) == before && start.elapsed() < BAKE_TIMEOUT {
        app.update();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(bake_count(app) > before, "the NavMesh was not rebaked");
}

fn session(app: &App) -> &acrux_sim::Simulation {
    &app.world().resource::<GameSession>().0
}

/// Tier and model of the building standing on `slot`.
fn building(app: &mut App, slot: &str) -> (u32, ContentId) {
    let mut query = app
        .world_mut()
        .query_filtered::<&StrongholdBuilding, With<Collider>>();
    let found: Vec<(u32, ContentId)> = query
        .iter(app.world())
        .filter(|b| b.slot_id.as_str() == slot)
        .map(|b| (b.tier, b.model_id.clone()))
        .collect();
    assert_eq!(found.len(), 1, "one '{slot}' building: {found:?}");
    found[0].clone()
}

/// The model `data/test_campaign` assigns to `slot` at `tier`.
fn authored_model(app: &App, slot: &str, tier: u32) -> ContentId {
    session(app)
        .stronghold_definition()
        .and_then(|d| d.slot(&id(slot)))
        .expect("authored slot")
        .model_at(tier)
        .clone()
}

fn treasury_and_timber(app: &App) -> (u64, u32) {
    let state = session(app).stronghold().expect("founded");
    (
        state.treasury,
        state.resources.get(&id("timber")).copied().unwrap_or(0),
    )
}

#[test]
fn test_upgrade_spends_takes_time_swaps_model_and_persists() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = keep_app(dir.path());
    assert!(session(&app).at_stronghold(), "the area was announced");
    let ruins = authored_model(&app, "gatehouse", 0);
    let built = authored_model(&app, "gatehouse", 1);
    assert_ne!(ruins, built);
    assert_eq!(building(&mut app, "gatehouse"), (0, ruins.clone()));
    let (gold, timber) = treasury_and_timber(&app);

    keep(
        &mut app,
        StrongholdCommand::StartUpgrade {
            slot_id: id("gatehouse"),
        },
    );
    let spent = treasury_and_timber(&app);
    assert_eq!(spent, (gold - 100, timber - 10));
    let save = |slot: &str| {
        GameCommand::Save(SaveCommand::Save {
            slot: slot.to_string(),
        })
    };
    send(&mut app, save("begun"));

    pass_days(&mut app, 1);
    assert_eq!(building(&mut app, "gatehouse"), (0, ruins.clone()));
    let bakes = bake_count(&app);
    pass_days(&mut app, 1);
    assert_eq!(building(&mut app, "gatehouse"), (1, built.clone()));
    wait_for_rebake(&mut app, bakes);
    send(&mut app, save("built"));
    let saved = treasury_and_timber(&app);

    // Loading the earlier save puts the ruins and the unfinished work back.
    let load = |slot: &str| {
        GameCommand::Save(SaveCommand::Load {
            slot: slot.to_string(),
        })
    };
    send(&mut app, load("begun"));
    assert_eq!(building(&mut app, "gatehouse"), (0, ruins));
    assert_eq!(treasury_and_timber(&app), spent);

    // A fresh client shows what the later save recorded.
    let mut fresh = keep_app(dir.path());
    send(&mut fresh, load("built"));
    assert_eq!(building(&mut fresh, "gatehouse"), (1, built));
    assert_eq!(treasury_and_timber(&fresh), saved);
    assert!(session(&fresh).at_stronghold());
}

/// Avatar slots in order, with the member each one shows.
fn avatar_slots(app: &mut App) -> Vec<(usize, acrux_domain::types::EntityUid)> {
    let mut query = app.world_mut().query::<&PartyAvatar>();
    let mut slots: Vec<_> = query.iter(app.world()).map(|a| (a.slot, a.uid)).collect();
    slots.sort_by_key(|(slot, _)| *slot);
    slots
}

fn party_slots(app: &App) -> Vec<(usize, acrux_domain::types::EntityUid)> {
    session(app)
        .party()
        .expect("party")
        .members()
        .iter()
        .map(|m| m.uid)
        .enumerate()
        .collect()
}

#[test]
fn test_benching_and_recalling_follow_with_avatars() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = keep_app(dir.path());
    let full = party_slots(&app);
    assert!(full.len() > 1, "the test party has companions");
    // Benching the lead also shifts every slot.
    let lead = session(&app).party().expect("party").lead_member_uid();
    let character_id = session(&app)
        .party()
        .and_then(|p| p.member(lead))
        .expect("lead")
        .id
        .clone();

    keep(&mut app, StrongholdCommand::Bench { member: lead });
    assert_eq!(avatar_slots(&mut app), party_slots(&app));
    assert_eq!(avatar_slots(&mut app).len(), full.len() - 1);

    keep(&mut app, StrongholdCommand::Recall { character_id });
    assert_eq!(avatar_slots(&mut app), party_slots(&app));
    assert_eq!(avatar_slots(&mut app).len(), full.len());
}

fn attacker_count(app: &mut App) -> usize {
    let mut query = app.world_mut().query::<&SiegeAttackerVisual>();
    query.iter(app.world()).count()
}

#[test]
fn test_siege_attackers_appear_and_leave_with_the_siege() {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut app = keep_app(dir.path());
    let expected = session(&app)
        .stronghold_definition()
        .and_then(|d| d.siege(&id("goblin_raid")))
        .expect("authored siege")
        .attackers
        .len();

    keep(
        &mut app,
        StrongholdCommand::TriggerSiege {
            siege_id: Some(id("goblin_raid")),
        },
    );
    assert!(session(&app).combat_active(), "the keep is under attack");
    assert_eq!(attacker_count(&mut app), expected);
    let mut query = app
        .world_mut()
        .query_filtered::<&acrux_client::session::InteractableEntity, With<SiegeAttackerVisual>>();
    let uids: Vec<_> = query.iter(app.world()).map(|i| i.uid).collect();
    for uid in uids {
        assert!(
            session(&app).actor(uid).is_some(),
            "visual matches an actor"
        );
    }

    // Winning is the simulation's business; the host only has to clean up.
    app.world_mut()
        .write_message(SimEvent(GameEvent::Stronghold(
            StrongholdEvent::SiegeResolved {
                siege_id: id("goblin_raid"),
                outcome: SiegeOutcome::Repelled,
                gold_lost: 0,
            },
        )));
    settle(&mut app);
    assert_eq!(attacker_count(&mut app), 0);
}

fn building_collider_extent(app: &mut App, slot: &str) -> (u32, ContentId, Vec3) {
    let mut query = app.world_mut().query::<(&StrongholdBuilding, &Collider)>();
    let found: Vec<(u32, ContentId, Vec3)> = query
        .iter(app.world())
        .filter(|(b, _)| b.slot_id.as_str() == slot)
        .map(|(b, c)| {
            let aabb = c.aabb(Vec3::ZERO, Quat::IDENTITY, 0.0);
            (b.tier, b.model_id.clone(), aabb.max - aabb.min)
        })
        .collect();
    assert_eq!(found.len(), 1, "one '{slot}' building: {found:?}");
    found[0].clone()
}

#[test]
fn test_procedural_stronghold_upgrades_swaps_collider_rebakes_and_accepts_non_fantasy_kinds() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
    let base_db = ContentDatabase::load_campaign(&root).expect("data/test_campaign loads");

    for kind_slug in ["sietch", "citadel"] {
        let mut db = base_db.clone();
        let ruined_id = id("proc_gate_ruined");
        let tier1_id = id("proc_gate_tier1");
        let ruined_ext = [1.2_f32, 0.5, 1.1];
        let tier1_ext = [2.6_f32, 2.2, 1.8];

        db.models
            .insert(ModelAssetDef {
                id: ruined_id.clone(),
                glb_path: String::new(),
                ahmt_path: String::new(),
                procedural: Some(ProceduralModelSpec::Building(ProceduralBuildingSpec {
                    footprint_m: [ruined_ext[0] * 2.0, ruined_ext[2] * 2.0],
                    ruin_factor: 0.75,
                    ..ProceduralBuildingSpec::default()
                })),
                scene_index: 0,
                scale: 1.0,
                axis_scale: [1.0, 1.0, 1.0],
                y_offset: 0.0,
                yaw_offset_deg: 0.0,
                collider: ColliderSpec::Cuboid {
                    half_extents: ruined_ext,
                },
                sockets: ModelSockets::default(),
                animations: AnimationClips::default(),
            })
            .expect("insert ruined procedural building");
        db.models
            .insert(ModelAssetDef {
                id: tier1_id.clone(),
                glb_path: String::new(),
                ahmt_path: String::new(),
                procedural: Some(ProceduralModelSpec::Building(ProceduralBuildingSpec {
                    footprint_m: [tier1_ext[0] * 2.0, tier1_ext[2] * 2.0],
                    ruin_factor: 0.0,
                    window_glow: true,
                    ..ProceduralBuildingSpec::default()
                })),
                scene_index: 0,
                scale: 1.0,
                axis_scale: [1.0, 1.0, 1.0],
                y_offset: 0.0,
                yaw_offset_deg: 0.0,
                collider: ColliderSpec::Cuboid {
                    half_extents: tier1_ext,
                },
                sockets: ModelSockets::default(),
                animations: AnimationClips::default(),
            })
            .expect("insert tier 1 procedural building");

        let sh = db.rules.stronghold.as_mut().expect("stronghold rules");
        sh.kind = id(kind_slug);
        let gatehouse = sh
            .building_slots
            .iter_mut()
            .find(|s| s.id.as_str() == "gatehouse")
            .expect("gatehouse slot");
        gatehouse.ruined_model_id = ruined_id.clone();
        gatehouse.tiers[0].model_id = tier1_id.clone();

        let campaign =
            ActiveCampaign::new(db, Some(id("outdoor_meadow")), Some(1)).expect("meadow exists");
        let mut app = headless_app(campaign);
        assert!(
            wait_for_navigation(&mut app, BAKE_TIMEOUT),
            "NavMesh never settled for kind '{kind_slug}'"
        );
        assert_eq!(
            session(&app)
                .stronghold_definition()
                .expect("stronghold definition")
                .kind
                .as_str(),
            kind_slug
        );

        let (tier0, model0, ext0) = building_collider_extent(&mut app, "gatehouse");
        assert_eq!(tier0, 0);
        assert_eq!(model0, ruined_id);
        let expected0 = Vec3::from_array(ruined_ext) * 2.0;
        assert!(
            ext0.abs_diff_eq(expected0, 1e-3),
            "tier 0 extent mismatch for '{kind_slug}': {ext0:?} vs {expected0:?}"
        );

        keep(
            &mut app,
            StrongholdCommand::StartUpgrade {
                slot_id: id("gatehouse"),
            },
        );
        let bakes = bake_count(&app);
        pass_days(&mut app, 2);

        let (tier1, model1, ext1) = building_collider_extent(&mut app, "gatehouse");
        assert_eq!(tier1, 1);
        assert_eq!(model1, tier1_id);
        let expected1 = Vec3::from_array(tier1_ext) * 2.0;
        assert!(
            ext1.abs_diff_eq(expected1, 1e-3),
            "tier 1 extent mismatch for '{kind_slug}': {ext1:?} vs {expected1:?}"
        );
        assert_ne!(ext0, ext1);
        wait_for_rebake(&mut app, bakes);
    }
}
