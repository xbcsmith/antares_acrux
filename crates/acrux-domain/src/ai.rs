// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Authored ambient AI profiles for NPCs and monsters (`areas/*.ron`).
//!
//! A profile combines one movement [`AiBehavior`] with optional
//! [`PerceptionProfile`] senses. The runtime brain lives in `acrux-sim`.

use crate::models::AnimationAction;
use crate::types::{ContentId, TimeOfDay, WorldPos};
use serde::{Deserialize, Serialize};

/// Default seconds a patrolling actor waits at each waypoint.
pub const DEFAULT_PATROL_PAUSE_SECS: f32 = 1.0;

fn default_patrol_pause() -> f32 {
    DEFAULT_PATROL_PAUSE_SECS
}

/// How a patrol route continues after its last waypoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum RouteMode {
    /// Return to the first waypoint and repeat.
    #[default]
    Loop,
    /// Walk the route backwards, then forwards again.
    PingPong,
    /// Stop at the last waypoint.
    Once,
}

/// One time-of-day assignment in a daily schedule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScheduleEntry {
    /// Period in which this entry applies.
    pub time: TimeOfDay,
    /// Anchor waypoint to walk to.
    pub waypoint_id: ContentId,
    /// Ambient animation played once at the anchor.
    #[serde(default)]
    pub animation: AnimationAction,
}

/// Ambient movement behavior of an actor.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum AiBehavior {
    /// Stand and fidget at the spawn position and orientation.
    #[default]
    Idle,
    /// Walk to random reachable points around a home position.
    Wander {
        /// Center of the wander area; the spawn position when omitted.
        #[serde(default)]
        home_pos: Option<WorldPos>,
        /// Maximum horizontal distance from home in meters.
        radius_m: f32,
        /// Seconds to rest after reaching each point.
        pause_seconds: f32,
    },
    /// Walk between authored area waypoints.
    Patrol {
        /// Ordered waypoint identifiers. When empty, the spawn's `waypoints`.
        #[serde(default)]
        waypoint_ids: Vec<ContentId>,
        /// What happens after the last waypoint.
        #[serde(default)]
        route_mode: RouteMode,
        /// Seconds to rest at each waypoint.
        #[serde(default = "default_patrol_pause")]
        pause_seconds: f32,
    },
    /// Move between anchor waypoints as the time of day changes.
    Schedule {
        /// Assignments; periods without one keep the previous anchor.
        entries: Vec<ScheduleEntry>,
    },
}

/// Sight and hearing senses of an actor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PerceptionProfile {
    /// Maximum sight distance in meters.
    pub sight_range_m: f32,
    /// Full width of the sight cone in degrees, centered on facing.
    pub sight_fov_deg: f32,
    /// Maximum distance at which movement can be heard.
    pub hearing_range_m: f32,
    /// Bonus added to the d20 perception roll against stealth.
    #[serde(default)]
    pub perception_modifier: i32,
}

/// Complete ambient AI configuration of one actor.
///
/// # Examples
///
/// ```
/// use acrux_domain::ai::{AiBehavior, AiProfile};
///
/// let profile: AiProfile =
///     ron::from_str("(behavior: Wander(radius_m: 4.0, pause_seconds: 2.0))")
///         .expect("valid RON");
/// assert!(matches!(profile.behavior, AiBehavior::Wander { .. }));
/// assert!(profile.perception.is_none());
/// ```
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AiProfile {
    /// Movement behavior.
    #[serde(default)]
    pub behavior: AiBehavior,
    /// Senses; an actor without them never reacts to the party.
    #[serde(default)]
    pub perception: Option<PerceptionProfile>,
}

/// How aware an actor is of the party.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
pub enum AlertState {
    /// Following its ambient behavior.
    #[default]
    Unaware,
    /// Investigating a sound or a glimpse.
    Suspicious,
    /// Engaging a detected target.
    Hostile,
}
