// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Command and event protocol types for Acrux simulation boundaries.

use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use serde::{Deserialize, Serialize};

/// Commands sent from the client or scripting layer to the simulation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GameCommand {
    /// Request loading an area by its content identifier.
    LoadArea {
        /// Identifier of the area definition to load.
        area_id: ContentId,
    },
    /// Request moving an entity to a target world position in meters.
    MoveEntity {
        /// Runtime UUIDv7 identifier of the entity.
        entity_uid: EntityUid,
        /// Target 3D position in meters.
        target: WorldPos,
    },
}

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
}
