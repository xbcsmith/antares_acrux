// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Point-buy attribute allocation at character creation.
//!
//! Attributes use the tabletop scale (default 10, modifier `(value - 10) / 2`),
//! so the classic table applies: scores `8..=15`, 27 points, where 8 to 13
//! cost `score - 8`, 14 costs 7, and 15 costs 9.

use crate::character::{CharacterSheet, Sex};
use crate::classes::ClassDefinition;
use crate::items::types::Alignment;
use crate::levels::LevelDatabase;
use crate::races::RaceDefinition;
use crate::stats::{Attribute, AttributePair, Stats};
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

const ATTRIBUTES: [Attribute; 7] = [
    Attribute::Might,
    Attribute::Intellect,
    Attribute::Personality,
    Attribute::Endurance,
    Attribute::Speed,
    Attribute::Accuracy,
    Attribute::Luck,
];

/// Budget, score bounds, and cost table of point buy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PointBuyRules {
    /// Points to spend across the seven attributes.
    pub budget: u16,
    /// Lowest allowed score (costs nothing).
    pub min_score: u8,
    /// Highest allowed score.
    pub max_score: u8,
    /// Cumulative cost of score `min_score + i` at index `i`.
    pub costs: Vec<u16>,
}

impl Default for PointBuyRules {
    fn default() -> Self {
        Self {
            budget: 27,
            min_score: 8,
            max_score: 15,
            costs: vec![0, 1, 2, 3, 4, 5, 7, 9],
        }
    }
}

/// Why an allocation is refused.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum PointBuyError {
    /// A score is under the minimum.
    #[error("{attribute:?} is {score}, below the minimum {min}")]
    BelowMin {
        /// Attribute.
        attribute: Attribute,
        /// Score given.
        score: u8,
        /// Minimum allowed.
        min: u8,
    },
    /// A score is over the maximum.
    #[error("{attribute:?} is {score}, above the maximum {max}")]
    AboveMax {
        /// Attribute.
        attribute: Attribute,
        /// Score given.
        score: u8,
        /// Maximum allowed.
        max: u8,
    },
    /// The cost table has no entry for a score in range.
    #[error("No cost defined for score {0}")]
    NoCost(u8),
    /// The allocation costs more than the budget.
    #[error("Allocation costs {spent} points, budget is {budget}")]
    OverBudget {
        /// Points the allocation costs.
        spent: u16,
        /// Budget.
        budget: u16,
    },
}

impl PointBuyRules {
    /// Cost of `score`, or `None` outside `min_score..=max_score` or the table.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::point_buy::PointBuyRules;
    ///
    /// let rules = PointBuyRules::default();
    /// assert_eq!([rules.point_cost(8), rules.point_cost(14), rules.point_cost(15)],
    ///            [Some(0), Some(7), Some(9)]);
    /// assert_eq!(rules.point_cost(16), None);
    /// ```
    #[must_use]
    pub fn point_cost(&self, score: u8) -> Option<u16> {
        if score < self.min_score || score > self.max_score {
            return None;
        }
        self.costs.get(usize::from(score - self.min_score)).copied()
    }

    /// Points `allocation` spends, from each attribute's `base` score.
    ///
    /// # Errors
    ///
    /// Returns [`PointBuyError`] for a score out of bounds or without a cost.
    pub fn total_cost(&self, allocation: &Stats) -> Result<u16, PointBuyError> {
        let mut spent = 0u16;
        for attribute in ATTRIBUTES {
            let score = allocation.get(attribute).base;
            if score < self.min_score {
                return Err(PointBuyError::BelowMin {
                    attribute,
                    score,
                    min: self.min_score,
                });
            }
            if score > self.max_score {
                return Err(PointBuyError::AboveMax {
                    attribute,
                    score,
                    max: self.max_score,
                });
            }
            spent =
                spent.saturating_add(self.point_cost(score).ok_or(PointBuyError::NoCost(score))?);
        }
        Ok(spent)
    }

    /// Checks bounds and budget and returns the points spent.
    ///
    /// # Errors
    ///
    /// Returns [`PointBuyError`] for a score below the minimum or above the
    /// maximum, or a total over the budget.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::point_buy::PointBuyRules;
    /// use acrux_domain::stats::Stats;
    ///
    /// let rules = PointBuyRules::default();
    /// // Seven attributes at 10 cost 2 points each.
    /// assert_eq!(rules.validate_allocation(&Stats::default())?, 14);
    /// # Ok::<(), acrux_domain::point_buy::PointBuyError>(())
    /// ```
    pub fn validate_allocation(&self, allocation: &Stats) -> Result<u16, PointBuyError> {
        let spent = self.total_cost(allocation)?;
        if spent > self.budget {
            return Err(PointBuyError::OverBudget {
                spent,
                budget: self.budget,
            });
        }
        Ok(spent)
    }

    /// Points left unspent.
    ///
    /// # Errors
    ///
    /// Returns [`PointBuyError`] as [`Self::validate_allocation`] does.
    pub fn remaining(&self, allocation: &Stats) -> Result<u16, PointBuyError> {
        Ok(self.budget - self.validate_allocation(allocation)?)
    }
}

/// Creates a level 1 character from a point-buy `allocation` (each attribute's
/// `base` is its bought score). Racial modifiers apply after the allocation.
///
/// # Errors
///
/// Returns [`PointBuyError`] when the allocation is invalid.
///
/// # Examples
///
/// ```
/// use acrux_domain::character::Sex;
/// use acrux_domain::classes::ClassDatabase;
/// use acrux_domain::items::types::Alignment;
/// use acrux_domain::levels::LevelDatabase;
/// use acrux_domain::point_buy::{create_character, PointBuyRules};
/// use acrux_domain::races::RaceDatabase;
/// use acrux_domain::stats::Stats;
/// use acrux_domain::types::ContentId;
///
/// let classes = ClassDatabase::from_ron(r#"[(id: "knight", name: "Knight", hit_die: 10)]"#)?;
/// let races = RaceDatabase::from_ron(r#"[(id: "dwarf", name: "Dwarf", stat_modifiers: {Endurance: 2})]"#)?;
/// let class = classes.iter().next().ok_or("class")?;
/// let race = races.iter().next().ok_or("race")?;
/// let hero = create_character(ContentId::new("ada")?, "Ada", class, race,
///     &Stats::default(), &PointBuyRules::default(), Alignment::default(),
///     Sex::Female, &LevelDatabase::default())?;
/// assert_eq!(hero.stats.endurance.base, 12);
/// assert_eq!(hero.sex, Sex::Female);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[allow(clippy::too_many_arguments)] // Identity, build, point-buy rules, and the campaign rules are all inputs.
pub fn create_character(
    id: ContentId,
    name: impl Into<String>,
    class: &ClassDefinition,
    race: &RaceDefinition,
    allocation: &Stats,
    rules: &PointBuyRules,
    alignment: Alignment,
    sex: Sex,
    levels: &LevelDatabase,
) -> Result<CharacterSheet, PointBuyError> {
    rules.validate_allocation(allocation)?;
    let mut stats = *allocation;
    for attribute in ATTRIBUTES {
        *stats.get_mut(attribute) = AttributePair::new(allocation.get(attribute).base);
    }
    let mut sheet = CharacterSheet::create_with(id, name, class, race, stats, levels);
    sheet.alignment = alignment;
    sheet.sex = sex;
    Ok(sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(scores: [u8; 7]) -> Stats {
        let mut s = Stats::default();
        for (attribute, score) in ATTRIBUTES.into_iter().zip(scores) {
            *s.get_mut(attribute) = AttributePair::new(score);
        }
        s
    }

    #[test]
    fn test_validate_allocation_checks_bounds_and_budget() {
        let rules = PointBuyRules::default();
        let cases: [([u8; 7], Result<u16, PointBuyError>); 5] = [
            ([8; 7], Ok(0)),
            // 15,15,15 = 27 exactly, rest at 8.
            ([15, 15, 15, 8, 8, 8, 8], Ok(27)),
            // 15,15,15 + one 9 = 28.
            (
                [15, 15, 15, 9, 8, 8, 8],
                Err(PointBuyError::OverBudget {
                    spent: 28,
                    budget: 27,
                }),
            ),
            (
                [7, 8, 8, 8, 8, 8, 8],
                Err(PointBuyError::BelowMin {
                    attribute: Attribute::Might,
                    score: 7,
                    min: 8,
                }),
            ),
            (
                [8, 16, 8, 8, 8, 8, 8],
                Err(PointBuyError::AboveMax {
                    attribute: Attribute::Intellect,
                    score: 16,
                    max: 15,
                }),
            ),
        ];
        for (scores, expected) in cases {
            assert_eq!(
                rules.validate_allocation(&stats(scores)),
                expected,
                "{scores:?}"
            );
        }
        assert_eq!(rules.remaining(&stats([8; 7])), Ok(27));
    }

    #[test]
    fn test_create_character_applies_race_after_allocation()
    -> Result<(), Box<dyn std::error::Error>> {
        let classes =
            crate::classes::ClassDatabase::from_ron(r#"[(id: "k", name: "K", hit_die: 10)]"#)?;
        let races = crate::races::RaceDatabase::from_ron(
            r#"[(id: "dwarf", name: "D", stat_modifiers: {Endurance: 2})]"#,
        )?;
        let class = classes.iter().next().ok_or("class")?;
        let race = races.iter().next().ok_or("race")?;
        let rules = PointBuyRules::default();
        let hero = create_character(
            ContentId::new("h")?,
            "H",
            class,
            race,
            &stats([8, 8, 8, 14, 8, 8, 8]),
            &rules,
            Alignment::default(),
            Sex::Female,
            &LevelDatabase::default(),
        )?;
        assert_eq!(hero.sex, Sex::Female);
        assert_eq!(
            (hero.stats.endurance.base, hero.stats.endurance.current),
            (16, 16)
        );
        // 16 endurance: modifier +3 on a d10 gives 13 hp.
        assert_eq!(hero.hp.base, 13);
        let over = create_character(
            ContentId::new("h")?,
            "H",
            class,
            race,
            &stats([15; 7]),
            &rules,
            Alignment::default(),
            Sex::Male,
            &LevelDatabase::default(),
        );
        assert!(matches!(over, Err(PointBuyError::OverBudget { .. })));
        Ok(())
    }
}
