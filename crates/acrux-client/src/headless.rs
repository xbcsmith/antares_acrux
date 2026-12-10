// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! A windowless application with the real gameplay plugins, and the checks
//! behind `--headless-verify`.

use crate::area_loader::ActiveCampaign;
use crate::session::{GameSession, SimCommand};
use crate::{
    AcruxPhase1Plugin, AcruxPhase2Plugin, AcruxPhase3Plugin, AcruxPhase4Plugin, AcruxPhase7Plugin,
};
use acrux_domain::ai::AiBehavior;
use acrux_domain::types::{EntityUid, WorldPos};
use acrux_nav::{NavQueries, NavTiles};
use acrux_protocol::GameCommand;
use avian3d::prelude::PhysicsPlugins;
use bevy::ecs::system::RunSystemOnce;
use bevy::gltf::Gltf;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::world_serialization::WorldAsset;
use std::collections::HashMap;
use std::time::{Duration, Instant};
use thiserror::Error;

/// Simulated duration of one headless frame.
pub const FRAME: Duration = Duration::from_millis(16);
/// Generous wall-clock bound for the first asynchronous NavMesh bake.
pub const BAKE_TIMEOUT: Duration = Duration::from_secs(120);

const WANDER_FRAMES: u32 = 600;
const MOVE_FRAMES: u32 = 900;
const MIN_ACTOR_TRAVEL_M: f32 = 0.5;
const MAX_FOLLOW_GAP_M: f32 = 6.0;

/// Why headless verification failed.
#[derive(Error, Debug)]
pub enum VerifyError {
    /// The party never spawned or the mesh never finished baking.
    #[error("no party and baked NavMesh within {0:?} ({1} tiles baked)")]
    NotReady(Duration, usize),
    /// The area has no wandering or patrolling actor to observe.
    #[error("area has no wandering or patrolling actor")]
    NoMovingActors,
    /// These actors did not move.
    #[error("actors did not move: {0}")]
    ActorsStuck(String),
    /// No reachable destination was found for the move order.
    #[error("no reachable destination near the lead")]
    NoDestination,
    /// The party did not arrive together.
    #[error("move order failed: {0}")]
    Party(String),
    /// A probe system could not run.
    #[error("probe failed: {0}")]
    Probe(String),
}

/// What a successful verification measured.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerifyReport {
    /// Baked NavMesh tiles.
    pub tiles: usize,
    /// Wandering and patrolling actors, all of which moved.
    pub moving_actors: usize,
    /// Smallest distance any of them covered.
    pub least_actor_travel_m: f32,
    /// Length of the party move order.
    pub order_distance_m: f32,
    /// Companions that came along.
    pub companions: usize,
    /// Largest remaining distance from a companion to the lead.
    pub widest_gap_m: f32,
}

/// Builds the application with every gameplay and screen-logic plugin but no
/// window or renderer.
///
/// Model handles are requested but nothing is decoded without the GLTF loader.
///
/// # Examples
///
/// ```no_run
/// # use acrux_client::area_loader::ActiveCampaign;
/// # fn run(campaign: ActiveCampaign) {
/// let mut app = acrux_client::headless::headless_app(campaign);
/// app.update();
/// # }
/// ```
pub fn headless_app(campaign: ActiveCampaign) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        TransformPlugin,
        bevy::input::InputPlugin,
        AssetPlugin::default(),
        bevy::mesh::MeshPlugin,
        PhysicsPlugins::default(),
    ));
    app.init_asset::<WorldAsset>().init_asset::<Gltf>();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    app.insert_resource(campaign);
    app.add_plugins((
        AcruxPhase1Plugin,
        AcruxPhase2Plugin,
        AcruxPhase3Plugin,
        AcruxPhase4Plugin,
        crate::AcruxPhase6Plugin,
        AcruxPhase7Plugin,
        crate::screens::ScreensLogicPlugin,
    ));
    app.finish();
    app.cleanup();
    app
}

/// Updates until the party exists and the NavMesh has settled. Baking runs on
/// background threads, so this is bounded by wall-clock time.
///
/// Returns `false` on timeout.
///
/// # Examples
///
/// ```no_run
/// use acrux_client::headless::{BAKE_TIMEOUT, wait_for_navigation};
/// # fn run(mut app: bevy::prelude::App) {
/// assert!(wait_for_navigation(&mut app, BAKE_TIMEOUT));
/// # }
/// ```
pub fn wait_for_navigation(app: &mut App, timeout: Duration) -> bool {
    let start = Instant::now();
    // The first frames only load the area, before there is anything to bake.
    let mut frames = 0u32;
    while start.elapsed() < timeout {
        app.update();
        frames += 1;
        let settled = app
            .world()
            .get_resource::<NavTiles>()
            .is_some_and(|t| t.has_settled() && t.tile_count() > 0);
        let party = app
            .world()
            .get_resource::<GameSession>()
            .is_some_and(|s| s.0.party().is_some());
        if settled && party && frames > 10 {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    false
}

/// A reachable walkable point roughly `distance` meters from `from`.
///
/// Tries the eight compass directions, starting north.
///
/// # Examples
///
/// ```no_run
/// use acrux_client::headless::reachable_point;
/// use acrux_domain::types::WorldPos;
/// # fn run(mut app: bevy::prelude::App) {
/// let target = reachable_point(&mut app, WorldPos::ZERO, 8.0);
/// # }
/// ```
pub fn reachable_point(app: &mut App, from: WorldPos, distance: f32) -> Option<WorldPos> {
    app.world_mut()
        .run_system_once(move |nav: NavQueries| {
            (0..8).find_map(|step| {
                let (sin, cos) = (step as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let target = nav.project(WorldPos::from_xyz(
                    from.x() + sin * distance,
                    from.y(),
                    from.z() - cos * distance,
                ))?;
                let path = nav.find_path(from, target)?;
                (!path.is_empty() && from.distance_xz(target) > distance * 0.75).then_some(target)
            })
        })
        .ok()
        .flatten()
}

fn party_positions(app: &App) -> Vec<(EntityUid, WorldPos)> {
    app.world()
        .resource::<GameSession>()
        .0
        .party()
        .map_or_else(Vec::new, |p| {
            p.members().iter().map(|m| (m.uid, m.position)).collect()
        })
}

/// Names of the actors expected to travel on their own.
fn travelling_actors(app: &App) -> Vec<(EntityUid, String)> {
    let session = &app.world().resource::<GameSession>().0;
    let campaign = app.world().resource::<ActiveCampaign>();
    let Some(area) = campaign.database.area(&campaign.active_area_id) else {
        return Vec::new();
    };
    session
        .actor_uids()
        .filter_map(|uid| {
            let name = &session.interactable(uid)?.name;
            let def = area.actors.iter().find(|a| &a.name == name)?;
            matches!(
                def.ai_profile.behavior,
                AiBehavior::Wander { .. } | AiBehavior::Patrol { .. }
            )
            .then(|| (uid, name.clone()))
        })
        .collect()
}

/// Lets ambient actors run, then orders the party somewhere and checks that
/// the companions come along.
///
/// # Errors
///
/// Returns [`VerifyError`] naming the first check that failed.
///
/// # Examples
///
/// ```no_run
/// # fn run(mut app: bevy::prelude::App) -> Result<(), acrux_client::headless::VerifyError> {
/// let report = acrux_client::headless::verify(&mut app)?;
/// assert!(report.tiles > 0);
/// # Ok(())
/// # }
/// ```
pub fn verify(app: &mut App) -> Result<VerifyReport, VerifyError> {
    if !wait_for_navigation(app, BAKE_TIMEOUT) {
        let tiles = app
            .world()
            .get_resource::<NavTiles>()
            .map_or(0, NavTiles::tile_count);
        return Err(VerifyError::NotReady(BAKE_TIMEOUT, tiles));
    }
    let tiles = app.world().resource::<NavTiles>().tile_count();

    let actors = travelling_actors(app);
    if actors.is_empty() {
        return Err(VerifyError::NoMovingActors);
    }
    let position = |app: &App, uid| {
        app.world()
            .resource::<GameSession>()
            .0
            .actor(uid)
            .map(|a| a.position)
    };
    let starts: HashMap<EntityUid, WorldPos> = actors
        .iter()
        .filter_map(|&(uid, _)| position(app, uid).map(|p| (uid, p)))
        .collect();
    let mut travel: HashMap<EntityUid, f32> = HashMap::new();
    for _ in 0..WANDER_FRAMES {
        app.update();
        for (&uid, start) in &starts {
            if let Some(now) = position(app, uid) {
                let best = travel.entry(uid).or_default();
                *best = best.max(start.distance_xz(now));
            }
        }
    }
    let covered = |uid| travel.get(uid).copied().unwrap_or_default();
    let stuck: Vec<String> = actors
        .iter()
        .filter(|(uid, _)| covered(uid) < MIN_ACTOR_TRAVEL_M)
        .map(|(uid, name)| format!("{name} ({:.2} m)", covered(uid)))
        .collect();
    if !stuck.is_empty() {
        return Err(VerifyError::ActorsStuck(stuck.join(", ")));
    }
    let least_actor_travel_m = actors
        .iter()
        .map(|(uid, _)| covered(uid))
        .fold(f32::MAX, f32::min);

    let before = party_positions(app);
    let lead = app
        .world()
        .resource::<GameSession>()
        .0
        .party()
        .map(|p| p.lead_member_uid())
        .ok_or_else(|| VerifyError::Probe("party vanished".to_string()))?;
    let lead_start = before
        .iter()
        .find(|(uid, _)| *uid == lead)
        .map(|&(_, p)| p)
        .ok_or_else(|| VerifyError::Probe("lead vanished".to_string()))?;
    let target = [8.0, 6.0, 4.0]
        .into_iter()
        .find_map(|d| reachable_point(app, lead_start, d))
        .ok_or(VerifyError::NoDestination)?;
    app.world_mut()
        .write_message(SimCommand(GameCommand::MovePartyTo { target }));

    let mut frames = 0;
    loop {
        app.update();
        frames += 1;
        let session = &app.world().resource::<GameSession>().0;
        let resting = party_positions(app)
            .iter()
            .all(|&(uid, _)| !session.is_moving(uid));
        if (frames > 30 && resting) || frames >= MOVE_FRAMES {
            break;
        }
    }

    let after = party_positions(app);
    let lead_end = after
        .iter()
        .find(|(uid, _)| *uid == lead)
        .map(|&(_, p)| p)
        .ok_or_else(|| VerifyError::Probe("lead vanished".to_string()))?;
    if lead_end.distance_xz(target) > 1.0 {
        return Err(VerifyError::Party(format!(
            "lead stopped at {:?}, short of {:?}",
            lead_end.to_array(),
            target.to_array()
        )));
    }
    let mut widest_gap_m = 0.0_f32;
    for (&(uid, end), &(_, start)) in after.iter().zip(&before) {
        if uid == lead {
            continue;
        }
        let gap = end.distance_xz(lead_end);
        widest_gap_m = widest_gap_m.max(gap);
        let walked = start.distance_xz(end);
        if gap > MAX_FOLLOW_GAP_M || walked < 1.0 {
            return Err(VerifyError::Party(format!(
                "a companion walked {walked:.1} m and is {gap:.1} m from the lead"
            )));
        }
    }

    Ok(VerifyReport {
        tiles,
        moving_actors: actors.len(),
        least_actor_travel_m,
        order_distance_m: lead_start.distance_xz(target),
        companions: after.len().saturating_sub(1),
        widest_gap_m,
    })
}
