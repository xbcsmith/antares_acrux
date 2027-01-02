// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Authoritative simulation core for Acrux.
//!
//! The simulation owns the party, interactables, ambient NPC and monster AI,
//! and the game clock. It has no engine dependency: collision, ground height,
//! navigation, sight, and crowd steering come from a [`MovementWorld`] supplied
//! by the host.

mod actors;
mod ai;
mod area_memory;
mod automap;
mod builds;
mod combat;
mod companions;
mod dialogue;
mod economy;
mod interact;
mod journal;
mod movement;
mod orders;
mod quests;
mod recruiting;
mod route;
mod save_game;
mod scripting;
mod simulation;
mod stronghold;

pub use actors::{ActorSpawn, ActorState, CrowdIntent, SimTrigger, SimWaypoint};
pub use ai::{
    EYE_HEIGHT_M, HOSTILE_MEMORY_SECS, INTERACTION_PAUSE_SECS, MELEE_REACH_M,
    PERCEPTION_INTERVAL_SECS, SUSPICION_SECS,
};
pub use combat::{FLEE_GRACE_SECS, MovePreview};
pub use companions::BANTER_CHECK_INTERVAL_SECS;
pub use dialogue::SPEAKER_SWITCH_RANGE_M;
pub use economy::EconomyState;
pub use interact::{DOORWAY_CLEARANCE_M, DoorState, SimInteractable};
pub use movement::{FlatGround, MovementWorld, PathOutcome};
pub use orders::{CATCH_UP_DISTANCE_M, COMPANION_FOLLOW_DISTANCE_M};
pub use route::{MAX_REPATHS, STUCK_TIMEOUT_SECS};
pub use save_game::{SaveError, SaveGameManager};
pub use scripting::{
    HEARTBEAT_SECS, MAX_CHAIN_DEPTH, MAX_HOOK_CALLS, ScriptSubject, SimDialogueContext,
};
pub use simulation::{MAX_ADVANCE_SECS, Simulation};

#[cfg(test)]
mod economy_test_support {
    pub(crate) use crate::economy::test_support::sim_with_party;
}
