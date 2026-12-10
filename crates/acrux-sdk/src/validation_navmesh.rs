// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! NavMesh connectivity checks: patrol and schedule waypoints, wander homes,
//! and quest objectives must be walkable and connected.
//!
//! There is no quest system yet, so a quest objective is any waypoint tagged
//! `quest_objective` or `quest_marker`.

use crate::database::ContentDatabase;
use crate::validation::CampaignValidationError;
use crate::validation_nav_geometry::{Ground, area_geometry, snapped};
use acrux_domain::ai::{AiBehavior, RouteMode};
use acrux_domain::areas::{AreaActorSpawn, AreaDefinition, AreaGenerator, AreaWaypointDef};
use acrux_domain::types::{ContentId, TimeOfDay, WorldPos};
use acrux_nav::{NavConfig, NavWorld, bake};
use acrux_terrain::{TerrainSampler, generate_wfc_dungeon};
use std::collections::BTreeMap;

/// Waypoint tags treated as quest objectives.
const QUEST_TAGS: [&str; 2] = ["quest_objective", "quest_marker"];
/// Agents snap to the mesh this far horizontally; farther markers are off-mesh.
const ON_MESH_TOLERANCE_M: f32 = 0.6;
/// Terrain baked beyond the outermost checked marker, to leave room for detours.
const OUTDOOR_MARGIN_M: f32 = 16.0;
/// Largest outdoor region edge that is baked for validation.
const MAX_OUTDOOR_SPAN_M: f32 = 384.0;

enum Check {
    OnMesh(String, WorldPos),
    Route(String, WorldPos, WorldPos),
}

pub(crate) fn validate_area_navmesh(
    db: &ContentDatabase,
    area_id: &ContentId,
    area: &AreaDefinition,
    findings: &mut Vec<CampaignValidationError>,
) {
    let skipped = |reason: String| CampaignValidationError::NavMeshCheckSkipped {
        area_id: area_id.clone(),
        reason,
    };
    let sampler = match &area.generator {
        AreaGenerator::Outdoor(config) => match TerrainSampler::new(config.clone()) {
            Ok(sampler) => Some(sampler),
            Err(err) => return findings.push(skipped(err.to_string())),
        },
        AreaGenerator::DungeonWfc(_) => None,
    };

    let checks = collect_checks(area, sampler.as_ref());
    if checks.is_empty() {
        return;
    }

    let ground = match (&area.generator, sampler) {
        (AreaGenerator::DungeonWfc(config), _) => match generate_wfc_dungeon(config) {
            Ok(layout) => Ground::Dungeon(layout),
            Err(err) => return findings.push(skipped(err.to_string())),
        },
        (AreaGenerator::Outdoor(_), Some(sampler)) => match outdoor_region(&checks) {
            Some(region) => Ground::Terrain(Box::new(sampler), region),
            None => {
                return findings.push(skipped(format!(
                    "checked markers span more than {MAX_OUTDOOR_SPAN_M} m"
                )));
            }
        },
        (AreaGenerator::Outdoor(_), None) => return,
    };

    match bake(
        &area_geometry(&db.models, area, &ground),
        NavConfig::default(),
    ) {
        Ok(world) => evaluate(area_id, &world, &checks, findings),
        Err(err) => findings.push(skipped(err.to_string())),
    }
}

fn evaluate(
    area_id: &ContentId,
    world: &NavWorld,
    checks: &[Check],
    findings: &mut Vec<CampaignValidationError>,
) {
    let on_mesh = |point: WorldPos| {
        world
            .project(point)
            .is_some_and(|p| p.distance_xz(point) <= ON_MESH_TOLERANCE_M)
    };
    for check in checks {
        match check {
            Check::OnMesh(context, point) if !on_mesh(*point) => {
                findings.push(CampaignValidationError::OffNavMesh {
                    area_id: area_id.clone(),
                    context: context.clone(),
                    position: point.to_array(),
                });
            }
            // Off-mesh endpoints are already reported by their own check.
            Check::Route(context, from, to)
                if on_mesh(*from) && on_mesh(*to) && world.find_path(*from, *to).is_none() =>
            {
                findings.push(CampaignValidationError::NavMeshDisconnected {
                    area_id: area_id.clone(),
                    context: context.clone(),
                });
            }
            _ => {}
        }
    }
}

fn collect_checks(area: &AreaDefinition, sampler: Option<&TerrainSampler>) -> Vec<Check> {
    // The client snaps outdoor waypoint heights to the terrain.
    let place = |w: &AreaWaypointDef| snapped(w.position, true, sampler);
    let waypoints: BTreeMap<&ContentId, WorldPos> =
        area.waypoints.iter().map(|w| (&w.id, place(w))).collect();

    let mut checks = Vec::new();
    for actor in &area.actors {
        actor_checks(actor, &waypoints, sampler, &mut checks);
    }

    // Matches the client's choice of party spawn.
    let spawn = area
        .waypoints
        .iter()
        .find(|w| w.tags.iter().any(|t| t == "party_spawn"))
        .or_else(|| area.waypoints.iter().min_by_key(|w| &w.id))
        .map_or(WorldPos::ZERO, place);
    let objectives: Vec<&AreaWaypointDef> = area
        .waypoints
        .iter()
        .filter(|w| w.tags.iter().any(|t| QUEST_TAGS.contains(&t.as_str())))
        .collect();
    if !objectives.is_empty() {
        checks.push(Check::OnMesh("party spawn".to_string(), spawn));
    }
    for objective in objectives {
        let name = format!("quest objective '{}'", objective.id);
        checks.push(Check::OnMesh(name.clone(), place(objective)));
        checks.push(Check::Route(
            format!("{name} from the party spawn"),
            spawn,
            place(objective),
        ));
    }
    checks
}

fn actor_checks(
    actor: &AreaActorSpawn,
    waypoints: &BTreeMap<&ContentId, WorldPos>,
    sampler: Option<&TerrainSampler>,
    checks: &mut Vec<Check>,
) {
    let spawn = snapped(actor.position, actor.snap_to_terrain, sampler);
    let (kind, route, closed): (&str, Vec<&ContentId>, bool) = match &actor.ai_profile.behavior {
        AiBehavior::Idle => return,
        AiBehavior::Wander { home_pos, .. } => {
            checks.push(Check::OnMesh(
                format!("wander home of actor '{}'", actor.id),
                home_pos.unwrap_or(spawn),
            ));
            return;
        }
        AiBehavior::Patrol {
            waypoint_ids,
            route_mode,
            ..
        } => {
            let ids = if waypoint_ids.is_empty() {
                &actor.waypoints
            } else {
                waypoint_ids
            };
            (
                "patrol",
                ids.iter().collect(),
                *route_mode == RouteMode::Loop,
            )
        }
        AiBehavior::Schedule { entries } => {
            let mut entries: Vec<_> = entries.iter().collect();
            entries.sort_by_key(|e| day_order(e.time));
            (
                "schedule",
                entries.iter().map(|e| &e.waypoint_id).collect(),
                true,
            )
        }
    };

    // Unknown waypoint IDs are reported by the schema checks.
    let stops: Vec<(&ContentId, WorldPos)> = route
        .into_iter()
        .filter_map(|id| waypoints.get(id).map(|p| (id, *p)))
        .collect();
    let Some(&(first_id, first)) = stops.first() else {
        return;
    };
    checks.push(Check::OnMesh(
        format!("spawn of actor '{}'", actor.id),
        spawn,
    ));
    for (id, point) in &stops {
        checks.push(Check::OnMesh(
            format!("{kind} waypoint '{id}' of actor '{}'", actor.id),
            *point,
        ));
    }
    let leg =
        |from: &str, to: &ContentId| format!("actor '{}' {kind} from {from} to '{to}'", actor.id);
    checks.push(Check::Route(leg("its spawn", first_id), spawn, first));
    let wrap = (closed && stops.len() > 2).then(|| (stops[stops.len() - 1], stops[0]));
    for ((a, from), (b, to)) in stops.windows(2).map(|w| (w[0], w[1])).chain(wrap) {
        checks.push(Check::Route(leg(&format!("'{a}'"), b), from, to));
    }
}

const fn day_order(time: TimeOfDay) -> u8 {
    match time {
        TimeOfDay::Dawn => 0,
        TimeOfDay::Morning => 1,
        TimeOfDay::Afternoon => 2,
        TimeOfDay::Dusk => 3,
        TimeOfDay::Evening => 4,
        TimeOfDay::Night => 5,
    }
}

/// Bounds of every checked point plus a margin, aligned to whole meters.
fn outdoor_region(checks: &[Check]) -> Option<[f32; 4]> {
    let points = checks.iter().flat_map(|check| match check {
        Check::OnMesh(_, p) => [*p, *p],
        Check::Route(_, from, to) => [*from, *to],
    });
    let mut region = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in points.filter(|p| p.x().is_finite() && p.z().is_finite()) {
        region = [
            region[0].min(p.x()),
            region[1].min(p.z()),
            region[2].max(p.x()),
            region[3].max(p.z()),
        ];
    }
    let [min_x, min_z, max_x, max_z] = region;
    let fits = |low: f32, high: f32| high >= low && high - low <= MAX_OUTDOOR_SPAN_M;
    (fits(min_x, max_x) && fits(min_z, max_z)).then(|| {
        [
            (min_x - OUTDOOR_MARGIN_M).floor(),
            (min_z - OUTDOOR_MARGIN_M).floor(),
            (max_x + OUTDOOR_MARGIN_M).ceil(),
            (max_z + OUTDOOR_MARGIN_M).ceil(),
        ]
    })
}
