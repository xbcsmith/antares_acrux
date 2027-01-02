// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Events emitted by the authoritative simulation.

use acrux_domain::ai::AlertState;
use acrux_domain::formation::{FormationKind, PartyFollowMode};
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
    /// The party formation changed.
    FormationChanged {
        /// New formation.
        formation: FormationKind,
    },
    /// The party follow mode changed.
    FollowModeChanged {
        /// New follow mode.
        mode: PartyFollowMode,
    },
    /// A member's hold mark changed.
    MemberHoldChanged {
        /// Affected member.
        entity_uid: EntityUid,
        /// Whether the member now holds position.
        hold: bool,
    },
    /// A door opened or closed; hosts update collision and navigation.
    DoorStateChanged {
        /// Door interactable.
        target_uid: EntityUid,
        /// Whether the door is now open.
        open: bool,
    },
    /// Someone tried a locked door.
    DoorLocked {
        /// Acting member.
        actor_uid: EntityUid,
        /// Door interactable.
        target_uid: EntityUid,
        /// Door display name.
        name: String,
    },
    /// An actor's awareness of the party changed.
    AlertChanged {
        /// Perceiving actor.
        entity_uid: EntityUid,
        /// New awareness.
        alert: AlertState,
        /// Party member that caused it, if any.
        target_uid: Option<EntityUid>,
    },
    /// A party member entered an area trigger volume.
    TriggerEntered {
        /// Trigger identifier from the area definition.
        trigger_id: ContentId,
        /// Member who entered.
        entity_uid: EntityUid,
    },
    /// A stranded companion was moved to a safe point near the lead.
    CompanionCaughtUp {
        /// Recovered member.
        entity_uid: EntityUid,
        /// Safe point.
        position: WorldPos,
    },
    /// A command could not be applied.
    CommandRejected {
        /// Human-readable reason.
        reason: String,
    },
    /// A tactical combat event (Phase 4).
    Combat(crate::combat::CombatEvent),
    /// An inventory, merchant, service, training, or rest event.
    Economy(crate::economy::EconomyEvent),
    /// A save or load event.
    Save(crate::save::SaveEvent),
    /// A dialogue session event (Phase 6).
    Dialogue(crate::dialogue::DialogueEvent),
    /// Something a campaign script did, or a script failure.
    Script(crate::script::ScriptNotice),
    /// A companion approval, quest, banter, or camp scene event.
    Companion(crate::companion::CompanionEvent),
    /// Quest log progress.
    Quest(crate::quest::QuestNotice),
    /// A character creation, feat, or multiclass event (Phase 6).
    Build(crate::build::BuildEvent),
    /// A stronghold event (Phase 7).
    Stronghold(crate::stronghold::StrongholdEvent),
    /// A journal entry or quest tracking event.
    Journal(crate::journal::JournalEvent),
    /// An automap pin or fog-of-war reveal event.
    Automap(crate::automap::AutomapEvent),
}
