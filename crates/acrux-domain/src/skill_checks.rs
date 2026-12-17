// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! d20 and flat-threshold skill checks across one or many party members.

use serde::{Deserialize, Serialize};

/// What a check must meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillCheckDifficulty {
    /// Skill value alone must reach the number.
    Threshold(i32),
    /// A d20 plus skill value must reach the difficulty class.
    D20(i32),
}

/// Which members attempt a party check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PartySkillScope {
    /// Only the Lead Character.
    #[default]
    ActiveLeader,
    /// The member with the highest value rolls once.
    BestInParty,
    /// Everyone rolls; one success is enough.
    AnyPartyMember,
    /// Everyone rolls; all must succeed.
    AllPartyMembers,
}

/// Outcome of a check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkillCheckResult {
    /// Whether it passed.
    pub success: bool,
    /// Index of the member whose result decided it.
    pub member: usize,
    /// The d20 result, if one was rolled.
    pub roll: Option<u8>,
    /// Total minus the required number.
    pub margin: i32,
}

fn attempt(
    member: usize,
    value: i32,
    difficulty: SkillCheckDifficulty,
    roll: &mut dyn FnMut(u8) -> u8,
) -> SkillCheckResult {
    let (die, required) = match difficulty {
        SkillCheckDifficulty::Threshold(n) => (None, n),
        SkillCheckDifficulty::D20(dc) => (Some(roll(20).clamp(1, 20)), dc),
    };
    let margin = value
        .saturating_add(die.map_or(0, i32::from))
        .saturating_sub(required);
    SkillCheckResult {
        success: margin >= 0,
        member,
        roll: die,
        margin,
    }
}

/// Runs a check over the members' effective values, in party order. `leader`
/// indexes the Lead Character and `roll(20)` supplies dice.
///
/// Returns `None` when `values` is empty or `leader` is out of range.
///
/// # Examples
///
/// ```
/// use acrux_domain::skill_checks::{PartySkillScope, SkillCheckDifficulty, check_party};
///
/// let mut ten = |_| 10;
/// let result = check_party(
///     &[1, 6], 0, PartySkillScope::BestInParty, SkillCheckDifficulty::D20(15), &mut ten,
/// );
/// assert!(result.is_some_and(|r| r.success && r.member == 1));
/// ```
#[must_use]
pub fn check_party(
    values: &[i32],
    leader: usize,
    scope: PartySkillScope,
    difficulty: SkillCheckDifficulty,
    roll: &mut dyn FnMut(u8) -> u8,
) -> Option<SkillCheckResult> {
    let leader_value = *values.get(leader)?;
    match scope {
        PartySkillScope::ActiveLeader => Some(attempt(leader, leader_value, difficulty, roll)),
        PartySkillScope::BestInParty => {
            let (member, value) = values.iter().enumerate().max_by_key(|(_, v)| **v)?;
            Some(attempt(member, *value, difficulty, roll))
        }
        PartySkillScope::AnyPartyMember | PartySkillScope::AllPartyMembers => {
            let results: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(i, v)| attempt(i, *v, difficulty, roll))
                .collect();
            if scope == PartySkillScope::AnyPartyMember {
                results.into_iter().max_by_key(|r| r.margin)
            } else {
                results.into_iter().min_by_key(|r| r.margin)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_check_party_per_scope_returns_expected() {
        use PartySkillScope::{ActiveLeader, AllPartyMembers, AnyPartyMember, BestInParty};
        let values = [2, 8, 4];
        let cases = [
            (ActiveLeader, false, 0),
            (BestInParty, true, 1),
            (AnyPartyMember, true, 1),
            (AllPartyMembers, false, 0),
        ];
        for (scope, success, member) in cases {
            let result = check_party(
                &values,
                0,
                scope,
                SkillCheckDifficulty::Threshold(5),
                &mut |_| 1,
            );
            assert_eq!(
                result.map(|r| (r.success, r.member)),
                Some((success, member)),
                "{scope:?}"
            );
        }
    }
}
