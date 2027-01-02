// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Commands accepted by the authoritative simulation.

use acrux_domain::formation::{FormationKind, PartyFollowMode};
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
    /// Place an entity at a world position immediately (scripts and tests).
    MoveEntity {
        /// Runtime UUIDv7 identifier of the entity.
        entity_uid: EntityUid,
        /// Target 3D position in meters.
        target: WorldPos,
    },
    /// Make a specific party member the Lead Character.
    SetLeadMember {
        /// Member to lead.
        entity_uid: EntityUid,
    },
    /// Make the member in a party slot (`0..6`) the Lead Character.
    SelectLeadSlot {
        /// Zero-based slot.
        slot: u8,
    },
    /// Make the next party member the Lead Character.
    CycleLead,
    /// Walk the whole party to a point on the ground.
    MovePartyTo {
        /// Destination in meters.
        target: WorldPos,
    },
    /// Set the Lead Character's direct movement input until changed.
    SteerLead {
        /// World-space `[x, z]` direction; zero length stops.
        direction: [f32; 2],
        /// Run rather than walk.
        run: bool,
    },
    /// Interact with a target, approaching it first when out of reach.
    Interact {
        /// Interactable to use.
        target_uid: EntityUid,
    },
    /// Choose the shape companions take around the lead.
    SetFormation {
        /// New formation.
        formation: FormationKind,
    },
    /// Choose which companions follow the lead.
    SetFollowMode {
        /// New follow mode.
        mode: PartyFollowMode,
    },
    /// Mark a member to stay put while in `HoldSelected` mode.
    SetMemberHold {
        /// Member to mark.
        entity_uid: EntityUid,
        /// Whether the member holds position.
        hold: bool,
    },
    /// Drop all queued movement and interaction orders.
    CancelOrders,
    /// Advance movement and the game clock.
    Advance {
        /// Real seconds elapsed.
        delta_secs: f32,
    },
    /// A tactical combat command (Phase 4).
    Combat(crate::combat::CombatCommand),
    /// An inventory, merchant, service, training, or rest command.
    Economy(crate::economy::EconomyCommand),
    /// A save or load command.
    Save(crate::save::SaveCommand),
    /// A dialogue session command (Phase 6).
    Dialogue(crate::dialogue::DialogueCommand),
    /// A character creation, feat, or multiclass command (Phase 6).
    Build(crate::build::BuildCommand),
    /// A stronghold management command (Phase 7).
    Stronghold(crate::stronghold::StrongholdCommand),
    /// A journal note or quest tracking command.
    Journal(crate::journal::JournalCommand),
    /// An automap pin or fog-of-war command.
    Automap(crate::automap::AutomapCommand),
}
