// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Actor AI profile, waypoint and trigger reference, and door flag checks.

use crate::validation::CampaignValidationError;
use acrux_domain::ai::{AiBehavior, PerceptionProfile};
use acrux_domain::areas::{AreaActorSpawn, AreaDefinition};
use acrux_domain::interaction::PropKind;
use acrux_domain::types::ContentId;
use std::collections::BTreeSet;

pub(crate) fn validate_area_ai(
    area_id: &ContentId,
    area: &AreaDefinition,
    findings: &mut Vec<CampaignValidationError>,
) {
    let waypoints: BTreeSet<&ContentId> = area.waypoints.iter().map(|w| &w.id).collect();
    let triggers: BTreeSet<&ContentId> = area.triggers.iter().map(|t| &t.id).collect();

    for actor in &area.actors {
        for reason in actor_problems(actor, &waypoints, &triggers) {
            findings.push(CampaignValidationError::InvalidAiProfile {
                area_id: area_id.clone(),
                actor_id: actor.id.clone(),
                reason,
            });
        }
    }

    for object in &area.interactables {
        let reason = match object.kind {
            PropKind::Door if object.locked && object.starts_open => {
                "is both locked and starts_open; it loads open"
            }
            PropKind::Door => continue,
            _ if object.locked || object.starts_open => {
                "sets locked or starts_open, which only doors use"
            }
            _ => continue,
        };
        findings.push(CampaignValidationError::IgnoredDoorFlags {
            area_id: area_id.clone(),
            object_id: object.id.clone(),
            reason,
        });
    }
}

fn actor_problems(
    actor: &AreaActorSpawn,
    waypoints: &BTreeSet<&ContentId>,
    triggers: &BTreeSet<&ContentId>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let unknown_waypoint = |id: &ContentId| {
        (!waypoints.contains(id)).then(|| format!("references unknown waypoint '{id}'"))
    };
    problems.extend(actor.waypoints.iter().filter_map(unknown_waypoint));
    for id in &actor.triggers {
        if !triggers.contains(id) {
            problems.push(format!("references unknown trigger '{id}'"));
        }
    }

    match &actor.ai_profile.behavior {
        AiBehavior::Idle => {}
        AiBehavior::Wander {
            home_pos,
            radius_m,
            pause_seconds,
        } => {
            if !(radius_m.is_finite() && *radius_m > 0.0) {
                problems.push(format!("wander radius_m must be > 0, got {radius_m}"));
            }
            if home_pos.is_some_and(|p| !p.to_array().iter().all(|v| v.is_finite())) {
                problems.push("wander home_pos must be finite".to_string());
            }
            problems.extend(pause_problem(*pause_seconds));
        }
        AiBehavior::Patrol {
            waypoint_ids,
            pause_seconds,
            ..
        } => {
            // The `waypoints` fallback was already checked above.
            problems.extend(waypoint_ids.iter().filter_map(unknown_waypoint));
            if waypoint_ids.is_empty() && actor.waypoints.is_empty() {
                problems.push("patrol has no waypoint_ids and no waypoints".to_string());
            }
            problems.extend(pause_problem(*pause_seconds));
        }
        AiBehavior::Schedule { entries } => {
            if entries.is_empty() {
                problems.push("schedule has no entries".to_string());
            }
            for (index, entry) in entries.iter().enumerate() {
                problems.extend(unknown_waypoint(&entry.waypoint_id));
                if entries[..index].iter().any(|e| e.time == entry.time) {
                    problems.push(format!("schedule lists {:?} more than once", entry.time));
                }
            }
        }
    }

    if let Some(senses) = &actor.ai_profile.perception {
        problems.extend(perception_problems(senses));
    }
    problems
}

fn pause_problem(pause_seconds: f32) -> Option<String> {
    (!(pause_seconds.is_finite() && pause_seconds >= 0.0))
        .then(|| format!("pause_seconds must be >= 0, got {pause_seconds}"))
}

fn perception_problems(senses: &PerceptionProfile) -> Vec<String> {
    let mut problems = Vec::new();
    for (field, value) in [
        ("sight_range_m", senses.sight_range_m),
        ("hearing_range_m", senses.hearing_range_m),
    ] {
        if !(value.is_finite() && value >= 0.0) {
            problems.push(format!("perception {field} must be >= 0, got {value}"));
        }
    }
    let fov = senses.sight_fov_deg;
    if !(fov > 0.0 && fov <= 360.0) {
        problems.push(format!(
            "perception sight_fov_deg must be within (0, 360], got {fov}"
        ));
    }
    problems
}
