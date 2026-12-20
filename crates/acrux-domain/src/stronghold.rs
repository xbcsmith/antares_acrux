// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Data-driven stronghold (keep, guildhall, or bastion) definitions loaded from
//! `data/stronghold.ron`, plus the runtime state and pure rules in [`state`].

pub mod state;

use crate::areas::TerrainStamp;
use crate::types::{ContentId, WorldPos};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use thiserror::Error;

pub use state::{
    ActiveMission, ActiveSiege, AgentRef, ConstructionProject, LedgerEntry, MAX_LEDGER_ENTRIES,
    ResearchOrder, StrongholdState, StrongholdStats, UpgradeError, companion_rating, total_minutes,
};

/// Minutes in one game day.
pub const MINUTES_PER_DAY: u64 = 24 * 60;

/// Extra width over which a building pad blends back into the terrain.
pub const PAD_FALLOFF_M: f32 = 3.0;

fn default_pad_radius() -> f32 {
    4.0
}

fn default_one_u32() -> u32 {
    1
}

/// An advisor or staff post.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum StaffRole {
    /// Commands the garrison; raises security.
    Marshal,
    /// Runs the estate; raises economy.
    Steward,
    /// Runs informants; raises security.
    Spymaster,
    /// Studies lore; raises research.
    Arcanist,
    /// Tends the faithful; raises prestige.
    Chaplain,
    /// Handles trade; raises economy.
    Merchant,
}

/// One of the four stronghold statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrongholdStat {
    /// Defense against sieges.
    Security,
    /// Renown.
    Prestige,
    /// Income.
    Economy,
    /// Crafting and scroll research.
    Research,
}

impl StaffRole {
    /// Every role in screen order.
    pub const ALL: [Self; 6] = [
        Self::Marshal,
        Self::Steward,
        Self::Spymaster,
        Self::Arcanist,
        Self::Chaplain,
        Self::Merchant,
    ];

    /// The statistic this role raises.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::stronghold::{StaffRole, StrongholdStat};
    ///
    /// assert_eq!(StaffRole::Steward.stat(), StrongholdStat::Economy);
    /// ```
    #[must_use]
    pub const fn stat(self) -> StrongholdStat {
        match self {
            Self::Marshal | Self::Spymaster => StrongholdStat::Security,
            Self::Steward | Self::Merchant => StrongholdStat::Economy,
            Self::Arcanist => StrongholdStat::Research,
            Self::Chaplain => StrongholdStat::Prestige,
        }
    }
}

/// A condition that must hold before something becomes available.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrongholdPrerequisite {
    /// A quest in `quests.ron` is completed.
    Quest(ContentId),
    /// A global flag is set.
    Flag(String),
    /// A building has reached a tier.
    Building {
        /// Building slot.
        slot: ContentId,
        /// Minimum tier, from 1.
        tier: u32,
    },
}

/// Passive effects of a built tier. A higher tier replaces the lower one's
/// bonuses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuildingBonus {
    /// Security added.
    pub security: i32,
    /// Prestige added.
    pub prestige: i32,
    /// Economy added.
    pub economy: i32,
    /// Research added.
    pub research: i32,
    /// Flat gold per day.
    pub daily_income: u32,
    /// Resources produced per day.
    pub daily_resources: BTreeMap<ContentId, u32>,
    /// Party attack roll bonus in combat.
    pub party_attack_bonus: i32,
    /// Party armor class bonus in combat.
    pub party_armor_class_bonus: i32,
}

/// One upgrade stage of a building slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingTier {
    /// Display name, such as "Timber Gate".
    pub name: String,
    /// `.glb` model in `models.ron` shown once built.
    pub model_id: ContentId,
    /// Treasury gold cost.
    #[serde(default)]
    pub gold_cost: u32,
    /// Resource cost.
    #[serde(default)]
    pub resource_cost: BTreeMap<ContentId, u32>,
    /// Game days of construction, at least 1.
    #[serde(default = "default_one_u32")]
    pub build_days: u32,
    /// Conditions to start construction.
    #[serde(default)]
    pub prerequisites: Vec<StrongholdPrerequisite>,
    /// Passive effects once built.
    #[serde(default)]
    pub bonuses: BuildingBonus,
    /// Gold per day to maintain.
    #[serde(default)]
    pub upkeep_per_day: u32,
}

/// A place in the hub area where one building can be raised in stages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildingSlot {
    /// Slot identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Pad center in the hub area; `y` is the flattened elevation.
    pub position: WorldPos,
    /// Facing yaw in degrees.
    #[serde(default)]
    pub yaw_deg: f32,
    /// Radius of the flattened terrain pad.
    #[serde(default = "default_pad_radius")]
    pub pad_radius_m: f32,
    /// `.glb` model shown before anything is built (tier 0).
    pub ruined_model_id: ContentId,
    /// Stages from tier 1 upward.
    pub tiers: Vec<BuildingTier>,
}

impl BuildingSlot {
    /// The definition of a built tier; `None` for tier 0 or past the last.
    #[must_use]
    pub fn tier(&self, tier: u32) -> Option<&BuildingTier> {
        let index = usize::try_from(tier.checked_sub(1)?).ok()?;
        self.tiers.get(index)
    }

    /// The `.glb` model to show at `tier`.
    #[must_use]
    pub fn model_at(&self, tier: u32) -> &ContentId {
        self.tier(tier)
            .map_or(&self.ruined_model_id, |t| &t.model_id)
    }

    /// The flattened terrain pad under this building.
    #[must_use]
    pub fn pad_stamp(&self) -> TerrainStamp {
        TerrainStamp::FlattenCircle {
            center: [self.position.x(), self.position.z()],
            radius: self.pad_radius_m,
            falloff: PAD_FALLOFF_M,
            target_elevation: self.position.y(),
        }
    }
}

/// An NPC who can be hired onto the staff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecialistDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// The post this specialist is trained for.
    pub role: StaffRole,
    /// Skill rating, added to the stat of an assigned role and to mission rolls.
    pub rating: u32,
    /// Treasury gold to hire.
    #[serde(default)]
    pub hire_cost: u32,
    /// Gold per day.
    #[serde(default)]
    pub upkeep_per_day: u32,
    /// Conditions to hire.
    #[serde(default)]
    pub prerequisites: Vec<StrongholdPrerequisite>,
}

/// What a successful mission or siege defense pays.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrongholdReward {
    /// Treasury gold.
    pub gold: u32,
    /// Resources.
    pub resources: BTreeMap<ContentId, u32>,
    /// Items placed in the stash.
    pub items: Vec<ContentId>,
    /// Permanent prestige.
    pub prestige: u32,
    /// Global flags to set.
    pub flags: Vec<String>,
}

/// A task a benched companion or specialist can be sent on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissionDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Description shown on the screen.
    #[serde(default)]
    pub description: String,
    /// Game days away, at least 1.
    #[serde(default = "default_one_u32")]
    pub days: u32,
    /// `d20 + rating` must reach this.
    pub difficulty: u32,
    /// Role whose training suits the mission; the rating is computed for it.
    pub role: StaffRole,
    /// Treasury gold to send.
    #[serde(default)]
    pub gold_cost: u32,
    /// Paid on success.
    #[serde(default)]
    pub rewards: StrongholdReward,
    /// Treasury gold lost on failure.
    #[serde(default)]
    pub failure_gold_loss: u32,
    /// Whether it can be run again after a success.
    #[serde(default)]
    pub repeatable: bool,
    /// Conditions to dispatch.
    #[serde(default)]
    pub prerequisites: Vec<StrongholdPrerequisite>,
}

/// A crafting or scroll research order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchRecipe {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Item produced, in `items.ron`.
    pub item_id: ContentId,
    /// Units produced.
    #[serde(default = "default_one_u32")]
    pub quantity: u32,
    /// Treasury gold cost.
    #[serde(default)]
    pub gold_cost: u32,
    /// Resource cost.
    #[serde(default)]
    pub resource_cost: BTreeMap<ContentId, u32>,
    /// Game days of work, at least 1.
    #[serde(default = "default_one_u32")]
    pub days: u32,
    /// Research stat required to queue.
    #[serde(default)]
    pub min_research: i32,
    /// Conditions to queue.
    #[serde(default)]
    pub prerequisites: Vec<StrongholdPrerequisite>,
}

/// One monster of a siege.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiegeAttacker {
    /// Monster in `monsters.ron`.
    pub monster_id: ContentId,
    /// Where it appears in the hub area.
    pub position: WorldPos,
    /// Facing yaw in degrees.
    #[serde(default)]
    pub yaw_deg: f32,
}

/// An attack on the keep.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiegeDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// `d20 + security` must reach this to repel an undefended siege.
    pub strength: u32,
    /// First day it can be announced; `None` means only scripts start it.
    #[serde(default)]
    pub first_day: Option<u32>,
    /// Days between later attacks; `None` means it happens once.
    #[serde(default)]
    pub interval_days: Option<u32>,
    /// Days between the warning and an undefended resolution.
    #[serde(default = "default_one_u32")]
    pub warning_days: u32,
    /// Monsters fought when the party defends in person.
    pub attackers: Vec<SiegeAttacker>,
    /// Paid when repelled.
    #[serde(default)]
    pub rewards: StrongholdReward,
    /// Treasury gold lost when the keep is sacked.
    #[serde(default)]
    pub defeat_gold_loss: u32,
    /// Conditions before it can be announced.
    #[serde(default)]
    pub prerequisites: Vec<StrongholdPrerequisite>,
}

/// Statistics a freshly founded stronghold starts with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BaseStats {
    /// Security.
    pub security: i32,
    /// Prestige.
    pub prestige: i32,
    /// Economy.
    pub economy: i32,
    /// Research.
    pub research: i32,
}

/// Income and upkeep rules.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EconomyRules {
    /// Flat gold per day.
    pub daily_stipend: u32,
    /// Gold per day for each point of economy.
    pub gold_per_economy_point: u32,
    /// Extra rents collected every seventh day.
    pub weekly_rent: u32,
    /// Resources produced per day.
    pub daily_resources: BTreeMap<ContentId, u32>,
    /// Gold per day to quarter one benched companion.
    pub companion_upkeep_per_day: u32,
}

/// The whole of `data/stronghold.ron`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrongholdDefinition {
    /// Identifier.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Campaign-authored holding kind slug (for example `"keep"`, `"sietch"`, or `"ranch"`).
    pub kind: ContentId,
    /// Area the buildings stand in.
    pub hub_area: ContentId,
    /// Treasury gold at founding.
    #[serde(default)]
    pub starting_treasury: u32,
    /// Resources at founding.
    #[serde(default)]
    pub starting_resources: BTreeMap<ContentId, u32>,
    /// Statistics at founding.
    #[serde(default)]
    pub base_stats: BaseStats,
    /// Income and upkeep.
    #[serde(default)]
    pub economy: EconomyRules,
    /// Upgradeable buildings.
    #[serde(default)]
    pub building_slots: Vec<BuildingSlot>,
    /// Hirable specialists.
    #[serde(default)]
    pub specialists: Vec<SpecialistDefinition>,
    /// Missions.
    #[serde(default)]
    pub missions: Vec<MissionDefinition>,
    /// Crafting and research orders.
    #[serde(default)]
    pub recipes: Vec<ResearchRecipe>,
    /// Sieges.
    #[serde(default)]
    pub sieges: Vec<SiegeDefinition>,
}

/// Why `stronghold.ron` could not be loaded.
#[derive(Error, Debug)]
pub enum StrongholdError {
    /// The file could not be read.
    #[error("Failed to read '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The RON did not match the schema.
    #[error("Failed to parse stronghold RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Two entries of one list share an identifier.
    #[error("Duplicate {kind} id '{id}'")]
    Duplicate {
        /// Which list.
        kind: &'static str,
        /// Repeated identifier.
        id: ContentId,
    },
    /// An entry breaks a rule of the schema.
    #[error("Invalid {kind} '{id}': {reason}")]
    Invalid {
        /// Which list.
        kind: &'static str,
        /// Offending entry.
        id: ContentId,
        /// What is wrong.
        reason: String,
    },
}

fn unique<'a>(
    kind: &'static str,
    ids: impl IntoIterator<Item = &'a ContentId>,
) -> Result<(), StrongholdError> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id) {
            return Err(StrongholdError::Duplicate {
                kind,
                id: id.clone(),
            });
        }
    }
    Ok(())
}

fn require(
    ok: bool,
    kind: &'static str,
    id: &ContentId,
    reason: &str,
) -> Result<(), StrongholdError> {
    if ok {
        Ok(())
    } else {
        Err(StrongholdError::Invalid {
            kind,
            id: id.clone(),
            reason: reason.to_string(),
        })
    }
}

impl StrongholdDefinition {
    /// Parses and structurally checks a definition. Cross-references to other
    /// databases are checked by the SDK validator.
    ///
    /// # Errors
    ///
    /// Returns [`StrongholdError`] for bad RON, duplicate ids, a slot with no
    /// tiers or a non-positive pad, zero durations or intervals, or a siege
    /// without attackers.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::stronghold::StrongholdDefinition;
    ///
    /// let keep = StrongholdDefinition::from_ron(
    ///     r#"(id: "keep", name: "Keep", kind: "keep", hub_area: "meadow")"#,
    /// )
    /// .expect("valid RON");
    /// assert!(keep.building_slots.is_empty());
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, StrongholdError> {
        let definition: Self = ron::from_str(text)?;
        definition.check()?;
        Ok(definition)
    }

    /// Reads and checks `path`.
    ///
    /// # Errors
    ///
    /// As [`Self::from_ron`], plus [`StrongholdError::Io`].
    pub fn load_from_file(path: &Path) -> Result<Self, StrongholdError> {
        let text = std::fs::read_to_string(path).map_err(|source| StrongholdError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_ron(&text)
    }

    fn check(&self) -> Result<(), StrongholdError> {
        unique("building slot", self.building_slots.iter().map(|s| &s.id))?;
        unique("specialist", self.specialists.iter().map(|s| &s.id))?;
        unique("mission", self.missions.iter().map(|s| &s.id))?;
        unique("recipe", self.recipes.iter().map(|s| &s.id))?;
        unique("siege", self.sieges.iter().map(|s| &s.id))?;
        for slot in &self.building_slots {
            require(
                !slot.tiers.is_empty(),
                "building slot",
                &slot.id,
                "needs a tier",
            )?;
            require(
                slot.pad_radius_m > 0.0,
                "building slot",
                &slot.id,
                "pad_radius_m must be positive",
            )?;
            require(
                slot.tiers.iter().all(|t| t.build_days > 0),
                "building slot",
                &slot.id,
                "build_days must be at least 1",
            )?;
        }
        for mission in &self.missions {
            require(
                mission.days > 0,
                "mission",
                &mission.id,
                "days must be at least 1",
            )?;
        }
        for recipe in &self.recipes {
            require(
                recipe.days > 0 && recipe.quantity > 0,
                "recipe",
                &recipe.id,
                "days and quantity must be at least 1",
            )?;
        }
        for siege in &self.sieges {
            require(
                !siege.attackers.is_empty(),
                "siege",
                &siege.id,
                "needs an attacker",
            )?;
            require(
                siege.warning_days > 0 && siege.interval_days != Some(0),
                "siege",
                &siege.id,
                "warning_days and interval_days must be at least 1",
            )?;
        }
        Ok(())
    }

    /// Looks up a building slot.
    #[must_use]
    pub fn slot(&self, id: &ContentId) -> Option<&BuildingSlot> {
        self.building_slots.iter().find(|s| &s.id == id)
    }

    /// Looks up a specialist.
    #[must_use]
    pub fn specialist(&self, id: &ContentId) -> Option<&SpecialistDefinition> {
        self.specialists.iter().find(|s| &s.id == id)
    }

    /// Looks up a mission.
    #[must_use]
    pub fn mission(&self, id: &ContentId) -> Option<&MissionDefinition> {
        self.missions.iter().find(|s| &s.id == id)
    }

    /// Looks up a recipe.
    #[must_use]
    pub fn recipe(&self, id: &ContentId) -> Option<&ResearchRecipe> {
        self.recipes.iter().find(|s| &s.id == id)
    }

    /// Looks up a siege.
    #[must_use]
    pub fn siege(&self, id: &ContentId) -> Option<&SiegeDefinition> {
        self.sieges.iter().find(|s| &s.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_from_ron_with_various_definitions_returns_expected() {
        let slot = |extra: &str| {
            format!(
                r#"(id: "g", name: "G", position: ((0.0, 0.0, 0.0)), ruined_model_id: "r", {extra})"#
            )
        };
        let tier = r#"tiers: [(name: "T", model_id: "t")]"#;
        let cases = [
            (format!("building_slots: [{}]", slot(tier)), true),
            (format!("building_slots: [{}]", slot("tiers: []")), false),
            (
                format!("building_slots: [{}, {}]", slot(tier), slot(tier)),
                false,
            ),
            (
                r#"sieges: [(id: "s", name: "S", strength: 5, attackers: [])]"#.to_string(),
                false,
            ),
            (
                r#"missions: [(id: "m", name: "M", days: 0, difficulty: 5, role: Marshal)]"#
                    .to_string(),
                false,
            ),
        ];
        for (body, expect_ok) in cases {
            let text = format!(r#"(id: "k", name: "K", kind: "keep", hub_area: "a", {body})"#);
            assert_eq!(
                StrongholdDefinition::from_ron(&text).is_ok(),
                expect_ok,
                "{text}"
            );
        }

        for slug in ["keep", "sietch", "ranch"] {
            let text = format!(r#"(id: "k", name: "K", kind: "{slug}", hub_area: "a")"#);
            let parsed = StrongholdDefinition::from_ron(&text);
            assert!(parsed.is_ok(), "kind slug '{slug}' must parse: {parsed:?}");
            if let Ok(def) = parsed {
                assert_eq!(def.kind.as_str(), slug);
            }
        }
        assert!(
            StrongholdDefinition::from_ron(r#"(id: "k", name: "K", hub_area: "a")"#).is_err(),
            "missing kind must be rejected"
        );
    }
}
