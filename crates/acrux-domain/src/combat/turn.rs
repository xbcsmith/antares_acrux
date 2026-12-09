// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Per-turn movement budget and the Action / Bonus Action / Reaction economy.

use crate::tactics::ActionCost;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Meters of movement gained or lost per Speed modifier point.
pub const MOVEMENT_PER_SPEED_MODIFIER_M: f32 = 0.5;

/// Tolerance for floating point movement comparisons.
const EPSILON_M: f32 = 1e-3;

/// Why a turn resource could not be spent.
#[derive(Error, Debug, Clone, Copy, PartialEq)]
pub enum TurnError {
    /// The Action, Bonus Action, or Reaction was already used.
    #[error("{0:?} already spent")]
    Spent(ActionCost),
    /// The path costs more than the remaining budget.
    #[error("Not enough movement (need {needed_m:.1} m, have {remaining_m:.1} m)")]
    NotEnoughMovement {
        /// Path cost.
        needed_m: f32,
        /// Budget left.
        remaining_m: f32,
    },
}

/// Per-round movement allowance in meters.
///
/// `race_base_m` is [`crate::tactics::BASE_MOVEMENT_M`] unless the race or
/// monster says otherwise. `condition_multiplier` is `0.0` when the combatant
/// cannot move. Slope cost is charged when the path is spent.
///
/// # Examples
///
/// ```
/// use acrux_domain::combat::turn::movement_budget_m;
///
/// assert_eq!(movement_budget_m(9.0, 10, 1.0), 9.0);
/// assert_eq!(movement_budget_m(9.0, 14, 0.5), 5.0);
/// ```
#[must_use]
pub fn movement_budget_m(race_base_m: f32, speed: u8, condition_multiplier: f32) -> f32 {
    let modifier = (i16::from(speed) - 10).div_euclid(2);
    let base = race_base_m + f32::from(modifier) * MOVEMENT_PER_SPEED_MODIFIER_M;
    base.max(0.0) * condition_multiplier.max(0.0)
}

/// The resources one combatant has left this round.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TurnResources {
    /// Allowance for one move, before any Dash.
    pub movement_budget_m: f32,
    /// Extra allowance granted by Dash.
    pub dash_bonus_m: f32,
    /// Movement already used this turn.
    pub movement_spent_m: f32,
    /// Whether the Action is unused.
    pub action: bool,
    /// Whether the Bonus Action is unused.
    pub bonus_action: bool,
    /// Whether the Reaction is unused.
    pub reaction: bool,
    /// Leaving melee reach provokes nothing for the rest of this turn.
    pub disengaged: bool,
}

impl TurnResources {
    /// Fresh resources with the given movement allowance.
    #[must_use]
    pub const fn new(movement_budget_m: f32) -> Self {
        Self {
            movement_budget_m,
            dash_bonus_m: 0.0,
            movement_spent_m: 0.0,
            action: true,
            bonus_action: true,
            reaction: true,
            disengaged: false,
        }
    }

    /// Refreshes everything, including the Reaction, at the start of a turn.
    pub fn start_turn(&mut self, movement_budget_m: f32) {
        *self = Self::new(movement_budget_m);
    }

    /// Ends the effects that only last for the combatant's own turn.
    pub fn end_turn(&mut self) {
        self.disengaged = false;
    }

    /// Movement still available.
    #[must_use]
    pub fn remaining_movement_m(&self) -> f32 {
        (self.movement_budget_m + self.dash_bonus_m - self.movement_spent_m).max(0.0)
    }

    /// Whether `cost` can be paid.
    #[must_use]
    pub const fn can_spend(&self, cost: ActionCost) -> bool {
        match cost {
            ActionCost::Action => self.action,
            ActionCost::BonusAction => self.bonus_action,
            ActionCost::Reaction => self.reaction,
            ActionCost::Free => true,
        }
    }

    /// Pays an action cost.
    ///
    /// # Errors
    ///
    /// Returns [`TurnError::Spent`] when that resource is already used.
    pub fn spend(&mut self, cost: ActionCost) -> Result<(), TurnError> {
        if !self.can_spend(cost) {
            return Err(TurnError::Spent(cost));
        }
        match cost {
            ActionCost::Action => self.action = false,
            ActionCost::BonusAction => self.bonus_action = false,
            ActionCost::Reaction => self.reaction = false,
            ActionCost::Free => {}
        }
        Ok(())
    }

    /// Deducts movement.
    ///
    /// # Errors
    ///
    /// Returns [`TurnError::NotEnoughMovement`] and spends nothing when
    /// `cost_m` exceeds the remaining budget.
    pub fn spend_movement(&mut self, cost_m: f32) -> Result<(), TurnError> {
        let remaining_m = self.remaining_movement_m();
        if cost_m > remaining_m + EPSILON_M {
            return Err(TurnError::NotEnoughMovement {
                needed_m: cost_m,
                remaining_m,
            });
        }
        self.movement_spent_m += cost_m.max(0.0);
        Ok(())
    }

    /// Spends `cost` to add one more movement allowance.
    ///
    /// # Errors
    ///
    /// Returns [`TurnError::Spent`] when `cost` is unavailable.
    pub fn dash(&mut self, cost: ActionCost) -> Result<(), TurnError> {
        self.spend(cost)?;
        self.dash_bonus_m += self.movement_budget_m;
        Ok(())
    }

    /// Spends `cost` to move without provoking opportunity attacks.
    ///
    /// # Errors
    ///
    /// Returns [`TurnError::Spent`] when `cost` is unavailable.
    pub fn disengage(&mut self, cost: ActionCost) -> Result<(), TurnError> {
        self.spend(cost)?;
        self.disengaged = true;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_turn_resources_movement_and_dash_deduct_budget() {
        let mut turn = TurnResources::new(9.0);
        assert!(turn.spend_movement(6.0).is_ok());
        assert!(turn.spend_movement(4.0).is_err());
        assert_eq!(turn.remaining_movement_m(), 3.0);
        assert!(turn.dash(ActionCost::Action).is_ok());
        assert_eq!(turn.remaining_movement_m(), 12.0);
        assert_eq!(
            turn.disengage(ActionCost::Action),
            Err(TurnError::Spent(ActionCost::Action))
        );
        assert!(!turn.disengaged);
        turn.start_turn(9.0);
        assert!(turn.action && turn.reaction && turn.remaining_movement_m() == 9.0);
    }
}
