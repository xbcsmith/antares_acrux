// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Companion arcs (`companions.ron`): approval, disposition tiers, personal
//! quest chains, and camp scenes.

use crate::banter::BanterLine;
use crate::rules_loader::{RulesError, parse_keyed, read};
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Lowest approval a companion can hold.
pub const APPROVAL_MIN: i16 = -100;
/// Highest approval a companion can hold.
pub const APPROVAL_MAX: i16 = 100;

/// How a companion feels about the party, from worst to best.
///
/// With the default thresholds: `-100..=-61` Hostile, `-60..=-21` Cold,
/// `-20..=20` Neutral, `21..=60` Warm, `61..=100` Devoted.
///
/// # Examples
///
/// ```
/// use acrux_domain::companion::ApprovalTier;
///
/// assert_eq!(ApprovalTier::from_approval(-61), ApprovalTier::Hostile);
/// assert_eq!(ApprovalTier::from_approval(0), ApprovalTier::Neutral);
/// assert!(ApprovalTier::Devoted > ApprovalTier::Warm);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ApprovalTier {
    /// Actively opposed to the party.
    Hostile,
    /// Distant and unfriendly.
    Cold,
    /// Neither warm nor cold.
    Neutral,
    /// Friendly.
    Warm,
    /// Fully loyal.
    Devoted,
}

/// The lowest approval at which each tier above `Hostile` begins.
///
/// # Examples
///
/// ```
/// use acrux_domain::companion::{ApprovalTier, TierThresholds};
///
/// let t = TierThresholds { cold: -50, neutral: -10, warm: 10, devoted: 50 };
/// assert_eq!(ApprovalTier::from_thresholds(-51, &t), ApprovalTier::Hostile);
/// assert_eq!(ApprovalTier::from_thresholds(50, &t), ApprovalTier::Devoted);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierThresholds {
    /// First approval value of `Cold`.
    pub cold: i16,
    /// First approval value of `Neutral`.
    pub neutral: i16,
    /// First approval value of `Warm`.
    pub warm: i16,
    /// First approval value of `Devoted`.
    pub devoted: i16,
}

impl Default for TierThresholds {
    fn default() -> Self {
        Self {
            cold: -60,
            neutral: -20,
            warm: 21,
            devoted: 61,
        }
    }
}

impl ApprovalTier {
    /// Tier of `approval` under the default thresholds.
    #[must_use]
    pub fn from_approval(approval: i16) -> Self {
        Self::from_thresholds(approval, &TierThresholds::default())
    }

    /// Tier of `approval` under custom thresholds.
    #[must_use]
    pub fn from_thresholds(approval: i16, t: &TierThresholds) -> Self {
        if approval >= t.devoted {
            Self::Devoted
        } else if approval >= t.warm {
            Self::Warm
        } else if approval >= t.neutral {
            Self::Neutral
        } else if approval >= t.cold {
            Self::Cold
        } else {
            Self::Hostile
        }
    }
}

/// The result of changing an approval value.
///
/// # Examples
///
/// ```
/// use acrux_domain::companion::CompanionApproval;
///
/// let change = CompanionApproval { value: 95 }.modify(20);
/// assert_eq!(change.to_value, 100);
/// assert!(change.clamped);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalChange {
    /// Value before the change.
    pub from_value: i16,
    /// Value after clamping.
    pub to_value: i16,
    /// Tier before.
    pub from_tier: ApprovalTier,
    /// Tier after.
    pub to_tier: ApprovalTier,
    /// Whether the requested change went past a limit and was cut short.
    pub clamped: bool,
}

impl ApprovalChange {
    /// Whether the companion moved to a different tier.
    #[must_use]
    pub fn tier_changed(&self) -> bool {
        self.from_tier != self.to_tier
    }
}

/// A companion's approval value, always within `-100..=100`.
///
/// # Examples
///
/// ```
/// use acrux_domain::companion::CompanionApproval;
///
/// let mut approval = CompanionApproval::default();
/// approval.modify(i16::MIN);
/// assert_eq!(approval.value, -100);
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionApproval {
    /// Current approval.
    pub value: i16,
}

impl CompanionApproval {
    /// Adds `delta`, clamping into the valid range, with default tiers.
    pub fn modify(&mut self, delta: i16) -> ApprovalChange {
        self.modify_with(delta, &TierThresholds::default())
    }

    /// Adds `delta`, clamping into the valid range, judging tiers by `t`.
    pub fn modify_with(&mut self, delta: i16, t: &TierThresholds) -> ApprovalChange {
        let from_value = self.value.clamp(APPROVAL_MIN, APPROVAL_MAX);
        let raw = i32::from(from_value) + i32::from(delta);
        let limited = raw.clamp(i32::from(APPROVAL_MIN), i32::from(APPROVAL_MAX));
        // The value was clamped into i16 range just above.
        let to_value = i16::try_from(limited).unwrap_or(from_value);
        self.value = to_value;
        ApprovalChange {
            from_value,
            to_value,
            from_tier: ApprovalTier::from_thresholds(from_value, t),
            to_tier: ApprovalTier::from_thresholds(to_value, t),
            clamped: raw != limited,
        }
    }
}

/// One link of a companion's personal quest chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalQuestHook {
    /// Quest in `quests.ron`.
    pub quest_id: ContentId,
    /// Tier the companion must reach before the quest starts.
    pub min_tier: ApprovalTier,
}

/// A scene played after a field rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampScene {
    /// Scene identifier, unique per companion.
    pub id: ContentId,
    /// Tier required to see it.
    pub min_tier: ApprovalTier,
    /// Dialogue to open, if the scene is interactive.
    #[serde(default)]
    pub dialogue_id: Option<ContentId>,
    /// Spoken lines for a non-interactive scene.
    #[serde(default)]
    pub lines: Vec<BanterLine>,
    /// Whether the scene plays only once per game.
    #[serde(default)]
    pub once: bool,
}

/// One entry of `companions.ron`.
///
/// # Examples
///
/// ```
/// use acrux_domain::companion::CompanionDatabase;
///
/// let db = CompanionDatabase::from_ron(
///     r#"[(id: "sera_arc", character_id: "sera", starting_approval: 10,
///          personal_quests: [(quest_id: "sera_1", min_tier: Warm)])]"#,
/// )
/// .expect("valid");
/// assert_eq!(db.len(), 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionDefinition {
    /// Identifier.
    pub id: ContentId,
    /// The `characters.ron` member this describes.
    pub character_id: ContentId,
    /// Approval before anything has happened.
    #[serde(default)]
    pub starting_approval: i16,
    /// Overrides the default tier boundaries.
    #[serde(default)]
    pub tier_thresholds: Option<TierThresholds>,
    /// Ordered quest chain: each unlocks at its tier once the previous quest
    /// is completed.
    #[serde(default)]
    pub personal_quests: Vec<PersonalQuestHook>,
    /// Scenes shown after a field rest.
    #[serde(default)]
    pub camp_scenes: Vec<CampScene>,
    /// Tags the companion approves of.
    #[serde(default)]
    pub likes: Vec<String>,
    /// Tags the companion disapproves of.
    #[serde(default)]
    pub dislikes: Vec<String>,
}

impl CompanionDefinition {
    /// Tier of `approval` for this companion.
    #[must_use]
    pub fn tier_of(&self, approval: i16) -> ApprovalTier {
        ApprovalTier::from_thresholds(approval, &self.tier_thresholds.unwrap_or_default())
    }

    fn validate(&self) -> Result<(), RulesError> {
        let invalid = |reason: &str| RulesError::Invalid {
            id: self.id.clone(),
            reason: reason.to_string(),
        };
        if !(APPROVAL_MIN..=APPROVAL_MAX).contains(&self.starting_approval) {
            return Err(invalid("starting_approval is outside -100..=100"));
        }
        if let Some(t) = &self.tier_thresholds {
            let ordered = APPROVAL_MIN < t.cold
                && t.cold < t.neutral
                && t.neutral < t.warm
                && t.warm < t.devoted
                && t.devoted <= APPROVAL_MAX;
            if !ordered {
                return Err(invalid("tier_thresholds must be strictly increasing"));
            }
        }
        let mut quests = BTreeSet::new();
        for hook in &self.personal_quests {
            if !quests.insert(&hook.quest_id) {
                return Err(invalid("a quest appears twice in personal_quests"));
            }
        }
        if self
            .personal_quests
            .windows(2)
            .any(|pair| pair[1].min_tier < pair[0].min_tier)
        {
            return Err(invalid("personal_quests min_tier must not decrease"));
        }
        let mut scenes = BTreeSet::new();
        for scene in &self.camp_scenes {
            if !scenes.insert(&scene.id) {
                return Err(invalid("duplicate camp scene id"));
            }
            if scene.dialogue_id.is_none() && scene.lines.is_empty() {
                return Err(invalid("a camp scene needs a dialogue_id or lines"));
            }
        }
        Ok(())
    }
}

/// All companion definitions, keyed by identifier.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CompanionDatabase {
    entries: BTreeMap<ContentId, CompanionDefinition>,
}

impl CompanionDatabase {
    /// Parses a RON list of definitions and validates each one.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on parse failure, duplicates, or invalid entries.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::companion::CompanionDatabase;
    ///
    /// assert!(CompanionDatabase::from_ron("[]").is_ok_and(|db| db.is_empty()));
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, RulesError> {
        let entries = parse_keyed(text, |entry: &CompanionDefinition| &entry.id)?;
        for entry in entries.values() {
            entry.validate()?;
        }
        Ok(Self { entries })
    }

    /// Reads and parses a RON file.
    ///
    /// # Errors
    ///
    /// Returns [`RulesError`] on I/O, parse, or validation failure.
    pub fn load_from_file(path: &Path) -> Result<Self, RulesError> {
        Self::from_ron(&read(path)?)
    }

    /// Looks up one definition.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&CompanionDefinition> {
        self.entries.get(id)
    }

    /// The definition describing party member `character_id`.
    #[must_use]
    pub fn by_character(&self, character_id: &ContentId) -> Option<&CompanionDefinition> {
        self.entries
            .values()
            .find(|d| &d.character_id == character_id)
    }

    /// Iterates definitions in identifier order.
    pub fn iter(&self) -> impl Iterator<Item = &CompanionDefinition> {
        self.entries.values()
    }

    /// Number of definitions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the database holds nothing.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Companion state a save must carry.
///
/// # Examples
///
/// ```
/// use acrux_domain::companion::CompanionProgress;
///
/// assert!(CompanionProgress::default().approvals.is_empty());
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompanionProgress {
    /// Approval of every companion whose approval has changed.
    #[serde(default)]
    pub approvals: BTreeMap<ContentId, i16>,
    /// Banter cooldowns and once-only record.
    #[serde(default)]
    pub banter: crate::banter::BanterState,
    /// Camp scenes already seen, as `(companion, scene)`.
    #[serde(default)]
    pub seen_scenes: BTreeSet<(ContentId, ContentId)>,
    /// Personal quests already started on a companion's behalf.
    #[serde(default)]
    pub unlocked_quests: BTreeSet<ContentId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_modify_with_extreme_deltas_clamps_and_reports_tiers() {
        // (start, delta, expected value, tier changed, clamped)
        let cases = [
            (0, i16::MAX, 100, true, true),
            (0, i16::MIN, -100, true, true),
            (100, i16::MAX, 100, false, true),
            (-100, i16::MIN, -100, false, true),
            (20, 1, 21, true, false),
            (21, -1, 20, true, false),
            (-20, -1, -21, true, false),
            (-60, -1, -61, true, false),
            (60, 1, 61, true, false),
            (0, 5, 5, false, false),
        ];
        for (start, delta, to, tier_changed, clamped) in cases {
            let mut approval = CompanionApproval { value: start };
            let change = approval.modify(delta);
            assert_eq!(change.to_value, to, "{start} + {delta}");
            assert_eq!(approval.value, to);
            assert_eq!(change.tier_changed(), tier_changed, "{start} + {delta}");
            assert_eq!(change.clamped, clamped, "{start} + {delta}");
        }
    }

    #[test]
    fn test_from_approval_at_boundaries_returns_documented_tier() {
        use ApprovalTier::*;
        let cases = [
            (-100, Hostile),
            (-61, Hostile),
            (-60, Cold),
            (-21, Cold),
            (-20, Neutral),
            (20, Neutral),
            (21, Warm),
            (60, Warm),
            (61, Devoted),
            (100, Devoted),
        ];
        for (value, tier) in cases {
            assert_eq!(ApprovalTier::from_approval(value), tier, "{value}");
        }
    }

    #[test]
    fn test_from_ron_with_various_companions_validates() {
        let cases = [
            (
                r#"[(id: "a", character_id: "sera", starting_approval: -5,
                    tier_thresholds: Some((cold: -50, neutral: -10, warm: 10, devoted: 50)),
                    personal_quests: [(quest_id: "q1", min_tier: Warm), (quest_id: "q2", min_tier: Devoted)],
                    camp_scenes: [(id: "s", min_tier: Warm, lines: [(speaker: "sera", text: "Hi")], once: true)],
                    likes: ["honor"])]"#,
                true,
            ),
            (
                r#"[(id: "a", character_id: "x", starting_approval: 101)]"#,
                false,
            ),
            (
                r#"[(id: "a", character_id: "x", tier_thresholds: Some((cold: 0, neutral: 0, warm: 1, devoted: 2)))]"#,
                false,
            ),
            (
                r#"[(id: "a", character_id: "x", personal_quests: [(quest_id: "q", min_tier: Warm), (quest_id: "q", min_tier: Devoted)])]"#,
                false,
            ),
            (
                r#"[(id: "a", character_id: "x", personal_quests: [(quest_id: "q", min_tier: Devoted), (quest_id: "r", min_tier: Warm)])]"#,
                false,
            ),
            (
                r#"[(id: "a", character_id: "x", camp_scenes: [(id: "s", min_tier: Warm)])]"#,
                false,
            ),
            (
                r#"[(id: "a", character_id: "x"), (id: "a", character_id: "y")]"#,
                false,
            ),
        ];
        for (text, ok) in cases {
            assert_eq!(CompanionDatabase::from_ron(text).is_ok(), ok, "{text}");
        }
    }
}
