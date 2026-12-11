// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Notices raised by campaign scripts (Phase 5).
//!
//! Scripts change the world by queuing commands that the simulation applies.
//! Effects that other commands already report (flags, items, doors) use the
//! existing events. The notices here cover what has no other event.

use acrux_domain::scripting::ScriptHook;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use serde::{Deserialize, Serialize};

/// A townsperson's service screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ServiceKind {
    /// Rest and lodging.
    Inn,
    /// Buying and selling.
    Merchant,
    /// Healing and cures.
    Temple,
    /// Level training.
    Training,
}

/// Something a script did or a failure it hit.
///
/// # Examples
///
/// ```
/// use acrux_protocol::script::ScriptNotice;
///
/// let notice = ScriptNotice::Bark {
///     speaker: "Guard".to_string(),
///     text: "Halt!".to_string(),
/// };
/// let ron = ron::to_string(&notice).expect("serializes");
/// assert_eq!(ron::from_str::<ScriptNotice>(&ron).expect("parses"), notice);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ScriptNotice {
    /// A short line of overhead speech.
    Bark {
        /// Display name of the speaker, or the raw reference if unresolved.
        speaker: String,
        /// Spoken text.
        text: String,
    },
    /// A script spawned an actor.
    ActorSpawned {
        /// Runtime identifier of the new actor.
        uid: EntityUid,
        /// Monster or NPC definition it was built from.
        definition_id: ContentId,
        /// Where it stands.
        position: WorldPos,
    },
    /// A script removed an actor.
    ActorDespawned {
        /// Runtime identifier of the removed actor.
        uid: EntityUid,
    },
    /// A script asked the host to load another area.
    AreaTransitionRequested {
        /// Area to load.
        area_id: ContentId,
        /// Arrival waypoint in that area, if named.
        waypoint: Option<String>,
    },
    /// A conversation asked for a townsperson's services.
    ServiceRequested {
        /// NPC definition.
        npc_id: ContentId,
        /// Which screen.
        service: ServiceKind,
    },
    /// A script changed a companion's approval.
    ///
    /// The simulation also applies the change to the companion's approval and
    /// emits the companion events; this notice is the script-side record.
    CompanionApprovalChanged {
        /// Companion reference as written by the script.
        companion: String,
        /// Signed change.
        delta: i32,
    },
    /// A script failed or a command could not be applied. The simulation
    /// carries on.
    Failed {
        /// Script that failed.
        script: ContentId,
        /// Hook that was running, or `None` for conditions and actions.
        hook: Option<ScriptHook>,
        /// Human-readable cause.
        message: String,
    },
}
