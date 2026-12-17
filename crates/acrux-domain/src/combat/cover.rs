// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Cover from visibility rays and the elevation advantage for ranged attacks.
//!
//! The host casts one ray per [`cover_sample_points`] entry and reports how
//! many reached the target.

use crate::types::WorldPos;
use serde::{Deserialize, Serialize};

/// Height advantage at which ranged attacks gain a bonus.
pub const ELEVATION_ADVANTAGE_M: f32 = 2.5;

/// Attack bonus granted by elevation advantage.
pub const ELEVATION_ATTACK_BONUS: i32 = 2;

/// How well a target is shielded from an observer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CoverLevel {
    /// Clear shot.
    #[default]
    None,
    /// At least half hidden.
    Half,
    /// At least three quarters hidden.
    ThreeQuarters,
    /// No line of sight at all.
    Full,
}

impl CoverLevel {
    /// Classifies cover from the number of unobstructed sample rays.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::combat::cover::CoverLevel;
    ///
    /// assert_eq!(CoverLevel::from_visibility(4, 8), CoverLevel::Half);
    /// assert_eq!(CoverLevel::from_visibility(0, 8), CoverLevel::Full);
    /// ```
    #[must_use]
    pub const fn from_visibility(visible: usize, total: usize) -> Self {
        if total == 0 || visible == 0 {
            Self::Full
        } else if visible * 4 <= total {
            Self::ThreeQuarters
        } else if visible * 2 <= total {
            Self::Half
        } else {
            Self::None
        }
    }

    /// Bonus to armor class and Dexterity-style saving throws.
    #[must_use]
    pub const fn defense_bonus(self) -> i32 {
        match self {
            Self::Half => 2,
            Self::ThreeQuarters => 5,
            Self::None | Self::Full => 0,
        }
    }

    /// Whether the target can be attacked at all.
    #[must_use]
    pub const fn has_line_of_sight(self) -> bool {
        !matches!(self, Self::Full)
    }
}

/// Eight points on the target (four heights, both silhouette edges) as seen
/// from `observer_eye`.
#[must_use]
pub fn cover_sample_points(
    observer_eye: WorldPos,
    target_feet: WorldPos,
    radius_m: f32,
    height_m: f32,
) -> [WorldPos; 8] {
    let dx = target_feet.x() - observer_eye.x();
    let dz = target_feet.z() - observer_eye.z();
    let length = dx.hypot(dz);
    // Unit vector across the line of sight.
    let (sx, sz) = if length > f32::EPSILON {
        (-dz / length, dx / length)
    } else {
        (1.0, 0.0)
    };
    // Edges are pulled in slightly so rays do not graze past the silhouette.
    let side = radius_m * 0.8;
    std::array::from_fn(|i| {
        let level = [0.15, 0.4, 0.65, 0.9][i / 2];
        let edge = if i % 2 == 0 { -side } else { side };
        WorldPos::from_xyz(
            target_feet.x() + sx * edge,
            target_feet.y() + height_m * level,
            target_feet.z() + sz * edge,
        )
    })
}

/// Ranged attack bonus for firing from at least [`ELEVATION_ADVANTAGE_M`] above.
#[must_use]
pub fn elevation_attack_bonus(attacker: WorldPos, target: WorldPos, ranged: bool) -> i32 {
    if ranged && attacker.y() - target.y() >= ELEVATION_ADVANTAGE_M - 1e-3 {
        ELEVATION_ATTACK_BONUS
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cover_level_from_visibility_gives_defense_bonus() {
        for (visible, level, bonus) in [
            (8, CoverLevel::None, 0),
            (5, CoverLevel::None, 0),
            (4, CoverLevel::Half, 2),
            (2, CoverLevel::ThreeQuarters, 5),
            (0, CoverLevel::Full, 0),
        ] {
            let cover = CoverLevel::from_visibility(visible, 8);
            assert_eq!((cover, cover.defense_bonus()), (level, bonus), "{visible}");
        }
    }

    #[test]
    fn test_elevation_attack_bonus_needs_height_and_range() {
        for (height, ranged, bonus) in [
            (2.5, true, 2),
            (2.4, true, 0),
            (4.0, false, 0),
            (-4.0, true, 0),
        ] {
            let attacker = WorldPos::from_xyz(0.0, height, 0.0);
            let got = elevation_attack_bonus(attacker, WorldPos::ZERO, ranged);
            assert_eq!(got, bonus, "height {height} ranged {ranged}");
        }
    }
}
