// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Automap fog-of-war and map-pin protocol types.

use acrux_domain::automap::{MapPin, MapPinIcon};
use acrux_domain::types::{ContentId, EntityUid};
use serde::{Deserialize, Serialize};

/// Commands mutating automap pins or revealing fog-of-war regions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AutomapCommand {
    /// Places a new player map pin.
    AddPin {
        /// Area containing the pin.
        area_id: ContentId,
        /// Dungeon floor level (`0` for ground floor / outdoors).
        floor_level: i32,
        /// World `[x, z]` coordinates in meters.
        position: [f32; 2],
        /// Short pin label.
        label: String,
        /// Optional longer note.
        note: String,
        /// Pin icon category.
        icon: MapPinIcon,
    },
    /// Updates an existing player map pin.
    EditPin {
        /// Pin identifier.
        id: EntityUid,
        /// Updated label.
        label: String,
        /// Updated note.
        note: String,
        /// Updated icon category.
        icon: MapPinIcon,
    },
    /// Removes an existing player map pin.
    RemovePin {
        /// Pin identifier.
        id: EntityUid,
    },
    /// Reveals a circular fog-of-war region in an area.
    RevealRegion {
        /// Target area identifier.
        area_id: ContentId,
        /// Target floor level.
        floor_level: i32,
        /// World `[x, z]` center in meters.
        center: [f32; 2],
        /// Reveal radius in meters.
        radius_m: f32,
    },
}

/// Events emitted when automap cells are revealed or pins change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AutomapEvent {
    /// One or more fog-of-war cells became newly explored.
    CellsRevealed {
        /// Area where cells were revealed.
        area_id: ContentId,
        /// Floor level where cells were revealed.
        floor_level: i32,
        /// Number of newly revealed cells.
        count: usize,
    },
    /// A new player map pin was added.
    PinAdded {
        /// Newly created pin.
        pin: MapPin,
    },
    /// An existing player map pin was updated.
    PinUpdated {
        /// Updated pin.
        pin: MapPin,
    },
    /// A player map pin was removed.
    PinRemoved {
        /// Identifier of the removed pin.
        id: EntityUid,
    },
}
