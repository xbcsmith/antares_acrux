// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Events emitted by the authoritative simulation.

use acrux_domain::interaction::InteractableKind;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use serde::{Deserialize, Serialize};

/// Authoritative events emitted by the simulation in response to commands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GameEvent {
    /// Emitted when an area has been loaded.
    AreaLoaded {
        /// Identifier of the loaded area.
        area_id: ContentId,
    },
    /// Emitted when an entity moved to a new position.
    EntityMoved {
        /// Runtime UUIDv7 identifier of the entity.
        entity_uid: EntityUid,
        /// Updated 3D position in meters.
        position: WorldPos,
    },
    /// The Lead Character changed.
    LeadChanged {
        /// New lead.
        entity_uid: EntityUid,
    },
    /// The party was ordered to a destination.
    MoveOrdered {
        /// Destination in meters.
        target: WorldPos,
    },
    /// A member gave up an order because something blocked the way.
    MovementBlocked {
        /// Blocked member.
        entity_uid: EntityUid,
    },
    /// The Lead Character started walking toward an out-of-reach target.
    InteractionQueued {
        /// Acting member.
        actor_uid: EntityUid,
        /// Target interactable.
        target_uid: EntityUid,
    },
    /// An interaction happened.
    Interacted {
        /// Acting member.
        actor_uid: EntityUid,
        /// Target interactable.
        target_uid: EntityUid,
        /// Target category.
        kind: InteractableKind,
        /// Target display name.
        name: String,
    },
    /// A queued interaction was abandoned.
    InteractionCancelled {
        /// Target that will not be used.
        target_uid: EntityUid,
    },
    /// A command could not be applied.
    CommandRejected {
        /// Human-readable reason.
        reason: String,
    },
}
