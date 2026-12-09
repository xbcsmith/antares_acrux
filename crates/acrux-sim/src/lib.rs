// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Authoritative simulation core for Acrux.
//!
//! The simulation owns the party, interactables, and game clock. It has no
//! engine dependency: collision and ground height come from a [`MovementWorld`]
//! supplied by the host.

mod movement;
mod simulation;

pub use movement::{FlatGround, MovementWorld, PathOutcome};
pub use simulation::{
    COMPANION_FOLLOW_DISTANCE_M, MAX_ADVANCE_SECS, STUCK_TIMEOUT_SECS, SimInteractable, Simulation,
};
