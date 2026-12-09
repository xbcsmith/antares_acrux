// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Spatial combat data shared by weapons, spells, and monster attacks.

use serde::{Deserialize, Serialize};

/// Standard melee reach in meters (`5 ft`).
pub const STANDARD_REACH_M: f32 = 1.5;

/// Reach-weapon melee reach in meters (`10 ft`).
pub const LONG_REACH_M: f32 = 3.0;

/// Base per-round movement in meters (`30 ft`).
pub const BASE_MOVEMENT_M: f32 = 9.0;

/// Which turn resource an activity spends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ActionCost {
    /// The turn's Action.
    #[default]
    Action,
    /// The turn's Bonus Action.
    BonusAction,
    /// The round's Reaction.
    Reaction,
    /// Spends nothing.
    Free,
}

/// An area-of-effect template in meters.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum AoeShape {
    /// Everything within a radius of the aim point.
    Sphere {
        /// Radius.
        radius_m: f32,
    },
    /// A cone from the caster toward the aim point.
    Cone {
        /// Length along the axis.
        length_m: f32,
        /// Full apex angle.
        angle_deg: f32,
    },
    /// A box from the caster toward the aim point.
    Line {
        /// Length.
        length_m: f32,
        /// Full width.
        width_m: f32,
    },
    /// An upright cylinder standing on the aim point.
    Cylinder {
        /// Radius.
        radius_m: f32,
        /// Height above the aim point.
        height_m: f32,
    },
}
