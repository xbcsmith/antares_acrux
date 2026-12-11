// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Interactable world objects and interaction range rules.

use crate::types::{ContentId, WorldPos};
use serde::{Deserialize, Serialize};

/// Largest height difference in meters across which an interaction is possible.
pub const INTERACTION_MAX_HEIGHT_DELTA_M: f32 = 2.5;

/// What kind of thing can be interacted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InteractableKind {
    /// A talkable character.
    Npc,
    /// A hostile creature.
    Monster,
    /// A door.
    Door,
    /// A chest or other container.
    Container,
    /// An item lying on the ground.
    GroundItem,
    /// A slain creature that can be searched.
    Body,
}

impl InteractableKind {
    /// Verb shown to the player for this kind.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::interaction::InteractableKind;
    ///
    /// assert_eq!(InteractableKind::Door.verb(), "Open");
    /// ```
    #[must_use]
    pub const fn verb(self) -> &'static str {
        match self {
            Self::Npc => "Talk to",
            Self::Monster => "Attack",
            Self::Door | Self::Container => "Open",
            Self::GroundItem => "Pick up",
            Self::Body => "Search",
        }
    }
}

/// Disposition of an animated area actor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ActorKind {
    /// A non-player character.
    #[default]
    Npc,
    /// A monster.
    Monster,
}

impl From<ActorKind> for InteractableKind {
    fn from(kind: ActorKind) -> Self {
        match kind {
            ActorKind::Npc => Self::Npc,
            ActorKind::Monster => Self::Monster,
        }
    }
}

/// Kind of a static interactable authored in an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PropKind {
    /// A door.
    Door,
    /// A chest or other container.
    Container,
    /// An item lying on the ground.
    GroundItem,
}

impl From<PropKind> for InteractableKind {
    fn from(kind: PropKind) -> Self {
        match kind {
            PropKind::Door => Self::Door,
            PropKind::Container => Self::Container,
            PropKind::GroundItem => Self::GroundItem,
        }
    }
}

/// A door, container, or ground item placed in an area (`interactables:`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InteractableDef {
    /// Unique identifier within the area.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Interaction category.
    pub kind: PropKind,
    /// Model identifier in `models.ron`.
    pub model_id: ContentId,
    /// World position in meters.
    pub position: WorldPos,
    /// Rotation around `+Y` in degrees.
    #[serde(default)]
    pub yaw_deg: f32,
    /// When `true` in outdoor zones, snaps `position.y` onto the terrain.
    #[serde(default)]
    pub snap_to_terrain: bool,
    /// Overrides the configured default interaction radius.
    #[serde(default)]
    pub interaction_radius_m: Option<f32>,
    /// Doors only: a locked door refuses to open.
    #[serde(default)]
    pub locked: bool,
    /// Doors only: whether the door is already open when the area loads.
    #[serde(default)]
    pub starts_open: bool,
    /// Items a container starts with (`items.ron` identifiers).
    #[serde(default)]
    pub contents: Vec<ContentId>,
    /// Script hooks bound to this content.
    #[serde(default)]
    pub scripts: crate::scripting::ScriptBindings,
}

/// Returns `true` when `actor` is close enough to `target` to interact.
///
/// Range is measured horizontally, with a separate cap on height difference so
/// that objects on another floor stay out of reach.
///
/// # Examples
///
/// ```
/// use acrux_domain::interaction::is_within_interaction_range;
/// use acrux_domain::types::WorldPos;
///
/// let chest = WorldPos::from_xyz(2.0, 0.0, 0.0);
/// assert!(is_within_interaction_range(WorldPos::ZERO, chest, 2.0));
/// assert!(!is_within_interaction_range(WorldPos::ZERO, chest, 1.5));
/// ```
#[must_use]
pub fn is_within_interaction_range(actor: WorldPos, target: WorldPos, radius_m: f32) -> bool {
    actor.distance_xz(target) <= radius_m
        && (actor.y() - target.y()).abs() <= INTERACTION_MAX_HEIGHT_DELTA_M
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_interaction_range_boundary_and_height_cap() {
        let target = WorldPos::from_xyz(0.0, 0.0, 2.0);
        assert!(is_within_interaction_range(WorldPos::ZERO, target, 2.0));
        assert!(!is_within_interaction_range(WorldPos::ZERO, target, 1.99));
        let upstairs = WorldPos::from_xyz(0.0, 4.0, 0.0);
        assert!(!is_within_interaction_range(WorldPos::ZERO, upstairs, 2.0));
    }

    #[test]
    fn test_kind_conversions() {
        assert_eq!(
            InteractableKind::from(ActorKind::Monster),
            InteractableKind::Monster
        );
        assert_eq!(
            InteractableKind::from(PropKind::GroundItem),
            InteractableKind::GroundItem
        );
    }
}
