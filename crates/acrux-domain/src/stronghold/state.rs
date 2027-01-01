// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Saved stronghold state and the pure rules that read it: statistics, income,
//! upkeep, upgrade checks, and companion ratings.

use super::{
    BuildingTier, MINUTES_PER_DAY, StaffRole, StrongholdDefinition, StrongholdPrerequisite,
    StrongholdReward, StrongholdStat,
};
use crate::party::Character;
use crate::stats::Attribute;
use crate::system_rules::ModifierRule;
use crate::types::{ContentId, GameTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Most treasury log entries kept.
pub const MAX_LEDGER_ENTRIES: usize = 100;

/// Minutes from the start of day 1 to `time`.
///
/// # Examples
///
/// ```
/// use acrux_domain::stronghold::total_minutes;
/// use acrux_domain::types::GameTime;
///
/// assert_eq!(total_minutes(GameTime { day: 2, hour: 1, minute: 5, second: 0 }), 1505);
/// ```
#[must_use]
pub fn total_minutes(time: GameTime) -> u64 {
    u64::from(time.day.saturating_sub(1)) * MINUTES_PER_DAY
        + u64::from(time.hour) * 60
        + u64::from(time.minute)
}

/// Someone who can hold a post or run a mission.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AgentRef {
    /// A benched companion, by authored character id.
    Companion(ContentId),
    /// A hired specialist.
    Specialist(ContentId),
}

/// A building tier under construction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConstructionProject {
    /// Building slot.
    pub slot: ContentId,
    /// Tier being built.
    pub tier: u32,
    /// [`total_minutes`] at which it is finished.
    pub complete_at: u64,
}

/// An agent away on a mission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveMission {
    /// Mission.
    pub mission_id: ContentId,
    /// Who went.
    pub agent: AgentRef,
    /// [`total_minutes`] at which they return.
    pub complete_at: u64,
}

/// A queued crafting or research order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchOrder {
    /// Recipe.
    pub recipe_id: ContentId,
    /// [`total_minutes`] at which it is finished.
    pub complete_at: u64,
}

/// An announced siege that has not been resolved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSiege {
    /// Siege.
    pub siege_id: ContentId,
    /// Day on which it resolves on its own if the party has not come.
    pub deadline_day: u32,
    /// Whether the party is fighting it now. Never saved, because combat
    /// cannot be saved.
    #[serde(skip)]
    pub engaged: bool,
}

/// One line of the treasury log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    /// Game day.
    pub day: u32,
    /// What happened.
    pub description: String,
    /// Change to the treasury.
    pub gold_delta: i64,
}

/// The four statistics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrongholdStats {
    /// Defense against sieges.
    pub security: i32,
    /// Renown.
    pub prestige: i32,
    /// Income.
    pub economy: i32,
    /// Crafting and research.
    pub research: i32,
}

impl StrongholdStats {
    fn add(&mut self, stat: StrongholdStat, amount: i32) {
        let value = match stat {
            StrongholdStat::Security => &mut self.security,
            StrongholdStat::Prestige => &mut self.prestige,
            StrongholdStat::Economy => &mut self.economy,
            StrongholdStat::Research => &mut self.research,
        };
        *value = value.saturating_add(amount);
    }
}

/// Why an upgrade cannot start.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum UpgradeError {
    /// No such building.
    #[error("there is no building '{0}'")]
    UnknownSlot(ContentId),
    /// Already at the last tier.
    #[error("that building is fully upgraded")]
    FullyUpgraded,
    /// Already being built.
    #[error("that building is already under construction")]
    InProgress,
    /// A prerequisite does not hold.
    #[error("requirement not met: {0}")]
    Prerequisite(String),
    /// Not enough treasury gold.
    #[error("the treasury needs {needed} gold but holds {held}")]
    Gold {
        /// Cost.
        needed: u32,
        /// Balance.
        held: u64,
    },
    /// Not enough of a resource.
    #[error("not enough {0}")]
    Resource(ContentId),
}

/// How good a companion is at a post: `1 + level / 2` plus the modifier of the
/// post's key attribute under the campaign's `rule`, never below 1.
#[must_use]
pub fn companion_rating(character: &Character, role: StaffRole, rule: &ModifierRule) -> u32 {
    let attribute = match role {
        StaffRole::Marshal => Attribute::Might,
        StaffRole::Steward | StaffRole::Arcanist => Attribute::Intellect,
        StaffRole::Spymaster => Attribute::Luck,
        StaffRole::Chaplain | StaffRole::Merchant => Attribute::Personality,
    };
    let (level, modifier) = character
        .sheet
        .as_ref()
        .map_or((1, 0), |s| (s.level, rule.of(s.stats.get(attribute))));
    let rating = i64::from(1 + level / 2) + i64::from(modifier);
    u32::try_from(rating.max(1)).unwrap_or(1)
}

/// Everything about the stronghold that a save must keep.
///
/// # Examples
///
/// ```
/// use acrux_domain::stronghold::{StrongholdDefinition, StrongholdState};
///
/// let keep = StrongholdDefinition::from_ron(
///     r#"(id: "keep", name: "Keep", kind: "keep", hub_area: "meadow", starting_treasury: 75)"#,
/// )
/// .expect("valid RON");
/// let state = StrongholdState::found(&keep, 1);
/// assert!(state.founded);
/// assert_eq!(state.treasury, 75);
/// ```
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StrongholdState {
    /// Whether the state has been set up from a definition.
    pub founded: bool,
    /// Gold held by the keep, separate from party gold.
    pub treasury: u64,
    /// Resources held.
    pub resources: BTreeMap<ContentId, u32>,
    /// Built tier of each slot; absent means ruined (0).
    pub tiers: BTreeMap<ContentId, u32>,
    /// Construction under way.
    pub projects: Vec<ConstructionProject>,
    /// Companions quartered at the keep.
    pub bench: Vec<Character>,
    /// Hired specialists.
    pub specialists: BTreeSet<ContentId>,
    /// Posts and who holds them.
    pub assignments: BTreeMap<StaffRole, AgentRef>,
    /// Missions under way.
    pub missions: Vec<ActiveMission>,
    /// Missions completed successfully.
    pub completed_missions: BTreeSet<ContentId>,
    /// Research queue, first in first out.
    pub research: Vec<ResearchOrder>,
    /// Finished goods and rewards waiting to be collected.
    pub stash: Vec<ContentId>,
    /// Permanent prestige earned from missions and sieges.
    pub earned_prestige: u32,
    /// The last day whose income and upkeep were applied.
    pub last_processed_day: u32,
    /// Upkeep could not be paid; specialists give no bonus until it is.
    pub in_arrears: bool,
    /// The siege awaiting resolution.
    pub siege: Option<ActiveSiege>,
    /// Day each scheduled siege is next due; absent once it will not recur.
    pub siege_schedule: BTreeMap<ContentId, u32>,
    /// Treasury log, oldest first.
    pub ledger: Vec<LedgerEntry>,
}

impl StrongholdState {
    /// A newly founded stronghold on `day`.
    #[must_use]
    pub fn found(definition: &StrongholdDefinition, day: u32) -> Self {
        Self {
            founded: true,
            treasury: u64::from(definition.starting_treasury),
            resources: definition.starting_resources.clone(),
            last_processed_day: day,
            siege_schedule: definition
                .sieges
                .iter()
                .filter_map(|s| s.first_day.map(|d| (s.id.clone(), d)))
                .collect(),
            ..Self::default()
        }
    }

    /// Built tier of a slot, 0 when ruined.
    #[must_use]
    pub fn tier(&self, slot: &ContentId) -> u32 {
        self.tiers.get(slot).copied().unwrap_or(0)
    }

    /// The highest tier any building has reached.
    #[must_use]
    pub fn highest_tier(&self) -> u32 {
        self.tiers.values().copied().max().unwrap_or(0)
    }

    /// Definitions of the tiers currently standing.
    pub fn built_tiers<'a>(
        &'a self,
        definition: &'a StrongholdDefinition,
    ) -> impl Iterator<Item = &'a BuildingTier> {
        definition
            .building_slots
            .iter()
            .filter_map(|slot| slot.tier(self.tier(&slot.id)))
    }

    /// Whether an agent is away on a mission.
    #[must_use]
    pub fn on_mission(&self, agent: &AgentRef) -> bool {
        self.missions.iter().any(|m| &m.agent == agent)
    }

    /// A benched companion by character id.
    #[must_use]
    pub fn benched(&self, id: &ContentId) -> Option<&Character> {
        self.bench.iter().find(|c| &c.id == id)
    }

    /// Whether the agent is quartered here (benched or hired).
    #[must_use]
    pub fn has_agent(&self, agent: &AgentRef) -> bool {
        match agent {
            AgentRef::Companion(id) => self.benched(id).is_some(),
            AgentRef::Specialist(id) => self.specialists.contains(id),
        }
    }

    /// Display name of an agent.
    #[must_use]
    pub fn agent_name(&self, definition: &StrongholdDefinition, agent: &AgentRef) -> String {
        match agent {
            AgentRef::Companion(id) => self
                .benched(id)
                .map_or_else(|| id.to_string(), |c| c.name.clone()),
            AgentRef::Specialist(id) => definition
                .specialist(id)
                .map_or_else(|| id.to_string(), |s| s.name.clone()),
        }
    }

    /// An agent's rating for a post. A specialist outside their own post
    /// contributes half, rounded down.
    #[must_use]
    pub fn rating(
        &self,
        definition: &StrongholdDefinition,
        agent: &AgentRef,
        role: StaffRole,
        rule: &ModifierRule,
    ) -> u32 {
        match agent {
            AgentRef::Companion(id) => self
                .benched(id)
                .map_or(0, |c| companion_rating(c, role, rule)),
            AgentRef::Specialist(id) => definition.specialist(id).map_or(0, |s| {
                if s.role == role {
                    s.rating
                } else {
                    s.rating / 2
                }
            }),
        }
    }

    /// Statistics from the base values, standing buildings, earned prestige,
    /// and staff who are present and paid.
    #[must_use]
    pub fn stats(&self, definition: &StrongholdDefinition, rule: &ModifierRule) -> StrongholdStats {
        let base = definition.base_stats;
        let mut stats = StrongholdStats {
            security: base.security,
            prestige: base
                .prestige
                .saturating_add(i32::try_from(self.earned_prestige).unwrap_or(i32::MAX)),
            economy: base.economy,
            research: base.research,
        };
        for tier in self.built_tiers(definition) {
            stats.add(StrongholdStat::Security, tier.bonuses.security);
            stats.add(StrongholdStat::Prestige, tier.bonuses.prestige);
            stats.add(StrongholdStat::Economy, tier.bonuses.economy);
            stats.add(StrongholdStat::Research, tier.bonuses.research);
        }
        for (role, agent) in &self.assignments {
            let unpaid = self.in_arrears && matches!(agent, AgentRef::Specialist(_));
            if unpaid || self.on_mission(agent) || !self.has_agent(agent) {
                continue;
            }
            let rating = self.rating(definition, agent, *role, rule);
            stats.add(role.stat(), i32::try_from(rating).unwrap_or(i32::MAX));
        }
        stats
    }

    /// Gold earned on `day`.
    #[must_use]
    pub fn daily_income(
        &self,
        definition: &StrongholdDefinition,
        day: u32,
        rule: &ModifierRule,
    ) -> u64 {
        let rules = &definition.economy;
        let economy = u64::try_from(self.stats(definition, rule).economy.max(0)).unwrap_or(0);
        let buildings: u64 = self
            .built_tiers(definition)
            .map(|t| u64::from(t.bonuses.daily_income))
            .sum();
        let rent = if day.is_multiple_of(7) {
            u64::from(rules.weekly_rent)
        } else {
            0
        };
        u64::from(rules.daily_stipend)
            + economy * u64::from(rules.gold_per_economy_point)
            + buildings
            + rent
    }

    /// Gold owed each day for buildings, specialists, and quartered companions.
    #[must_use]
    pub fn daily_upkeep(&self, definition: &StrongholdDefinition) -> u64 {
        let buildings: u64 = self
            .built_tiers(definition)
            .map(|t| u64::from(t.upkeep_per_day))
            .sum();
        let specialists: u64 = self
            .specialists
            .iter()
            .filter_map(|id| definition.specialist(id))
            .map(|s| u64::from(s.upkeep_per_day))
            .sum();
        let companions =
            self.bench.len() as u64 * u64::from(definition.economy.companion_upkeep_per_day);
        buildings + specialists + companions
    }

    /// Resources produced each day.
    #[must_use]
    pub fn daily_resources(&self, definition: &StrongholdDefinition) -> BTreeMap<ContentId, u32> {
        let mut total = definition.economy.daily_resources.clone();
        for tier in self.built_tiers(definition) {
            for (id, amount) in &tier.bonuses.daily_resources {
                let entry = total.entry(id.clone()).or_insert(0);
                *entry = entry.saturating_add(*amount);
            }
        }
        total
    }

    /// The first unmet prerequisite, described for the player.
    #[must_use]
    pub fn unmet(
        &self,
        prerequisites: &[StrongholdPrerequisite],
        quest_completed: &dyn Fn(&ContentId) -> bool,
        flag: &dyn Fn(&str) -> bool,
    ) -> Option<String> {
        prerequisites.iter().find_map(|p| match p {
            StrongholdPrerequisite::Quest(id) => {
                (!quest_completed(id)).then(|| format!("quest '{id}'"))
            }
            StrongholdPrerequisite::Flag(name) => (!flag(name)).then(|| format!("'{name}'")),
            StrongholdPrerequisite::Building { slot, tier } => {
                (self.tier(slot) < *tier).then(|| format!("{slot} tier {tier}"))
            }
        })
    }

    /// Checks that the treasury and stores cover a cost.
    ///
    /// # Errors
    ///
    /// Returns [`UpgradeError::Gold`] or [`UpgradeError::Resource`].
    pub fn can_afford(
        &self,
        gold: u32,
        resources: &BTreeMap<ContentId, u32>,
    ) -> Result<(), UpgradeError> {
        if self.treasury < u64::from(gold) {
            return Err(UpgradeError::Gold {
                needed: gold,
                held: self.treasury,
            });
        }
        for (id, amount) in resources {
            if self.resources.get(id).copied().unwrap_or(0) < *amount {
                return Err(UpgradeError::Resource(id.clone()));
            }
        }
        Ok(())
    }

    /// Deducts a cost. Nothing changes on error.
    ///
    /// # Errors
    ///
    /// As [`Self::can_afford`].
    pub fn pay(
        &mut self,
        gold: u32,
        resources: &BTreeMap<ContentId, u32>,
    ) -> Result<(), UpgradeError> {
        self.can_afford(gold, resources)?;
        self.treasury -= u64::from(gold);
        for (id, amount) in resources {
            if let Some(held) = self.resources.get_mut(id) {
                *held -= amount;
            }
        }
        Ok(())
    }

    /// The tier that would be built next, if the upgrade may start now.
    ///
    /// # Errors
    ///
    /// Returns [`UpgradeError`] explaining why not.
    pub fn check_upgrade<'a>(
        &self,
        definition: &'a StrongholdDefinition,
        slot_id: &ContentId,
        quest_completed: &dyn Fn(&ContentId) -> bool,
        flag: &dyn Fn(&str) -> bool,
    ) -> Result<(u32, &'a BuildingTier), UpgradeError> {
        let slot = definition
            .slot(slot_id)
            .ok_or_else(|| UpgradeError::UnknownSlot(slot_id.clone()))?;
        if self.projects.iter().any(|p| &p.slot == slot_id) {
            return Err(UpgradeError::InProgress);
        }
        let next = self.tier(slot_id) + 1;
        let tier = slot.tier(next).ok_or(UpgradeError::FullyUpgraded)?;
        if let Some(missing) = self.unmet(&tier.prerequisites, quest_completed, flag) {
            return Err(UpgradeError::Prerequisite(missing));
        }
        self.can_afford(tier.gold_cost, &tier.resource_cost)?;
        Ok((next, tier))
    }

    /// Adds a reward to the stores. Flags are returned for the caller to set.
    pub fn grant(&mut self, reward: &StrongholdReward) {
        self.treasury = self.treasury.saturating_add(u64::from(reward.gold));
        for (id, amount) in &reward.resources {
            let entry = self.resources.entry(id.clone()).or_insert(0);
            *entry = entry.saturating_add(*amount);
        }
        self.stash.extend(reward.items.iter().cloned());
        self.earned_prestige = self.earned_prestige.saturating_add(reward.prestige);
    }

    /// Appends to the treasury log, dropping the oldest past the cap.
    pub fn record(&mut self, day: u32, description: impl Into<String>, gold_delta: i64) {
        if self.ledger.len() >= MAX_LEDGER_ENTRIES {
            self.ledger.remove(0);
        }
        self.ledger.push(LedgerEntry {
            day,
            description: description.into(),
            gold_delta,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> ContentId {
        ContentId::new(text).unwrap_or_else(|_| unreachable!("test slug"))
    }

    fn keep() -> Option<StrongholdDefinition> {
        StrongholdDefinition::from_ron(
            r#"(id: "k", name: "K", kind: "keep", hub_area: "a",
                starting_treasury: 100,
                starting_resources: {"timber": 5},
                base_stats: (economy: 2),
                economy: (daily_stipend: 10, gold_per_economy_point: 3, weekly_rent: 50,
                    companion_upkeep_per_day: 4),
                building_slots: [(id: "gate", name: "Gate", position: ((0.0, 0.0, 0.0)),
                    ruined_model_id: "ruin",
                    tiers: [(name: "T1", model_id: "t1", gold_cost: 60,
                        resource_cost: {"timber": 5}, upkeep_per_day: 2,
                        prerequisites: [Quest("q"), Flag("f")],
                        bonuses: (security: 4, daily_income: 7))])],
                specialists: [(id: "s", name: "S", role: Steward, rating: 4,
                    upkeep_per_day: 3)],
            )"#,
        )
        .ok()
    }

    #[test]
    fn test_check_upgrade_with_various_states_returns_expected() {
        let Some(def) = keep() else {
            return assert!(keep().is_some());
        };
        let gate = id("gate");
        let broke = |s: &mut StrongholdState| s.treasury = 1;
        let no_timber = |s: &mut StrongholdState| s.resources.clear();
        let busy = |s: &mut StrongholdState| {
            s.projects.push(ConstructionProject {
                slot: id("gate"),
                tier: 1,
                complete_at: 0,
            });
        };
        let maxed = |s: &mut StrongholdState| {
            s.tiers.insert(id("gate"), 1);
        };
        let ok = |_: &mut StrongholdState| {};
        type Setup<'a> = &'a dyn Fn(&mut StrongholdState);
        let cases: [(Setup, bool, Option<UpgradeError>); 6] = [
            (&ok, true, None),
            (
                &ok,
                false,
                Some(UpgradeError::Prerequisite("quest 'q'".to_string())),
            ),
            (
                &broke,
                true,
                Some(UpgradeError::Gold {
                    needed: 60,
                    held: 1,
                }),
            ),
            (&no_timber, true, Some(UpgradeError::Resource(id("timber")))),
            (&busy, true, Some(UpgradeError::InProgress)),
            (&maxed, true, Some(UpgradeError::FullyUpgraded)),
        ];
        for (setup, quest_done, expected) in cases {
            let mut state = StrongholdState::found(&def, 1);
            setup(&mut state);
            let result = state.check_upgrade(&def, &gate, &|_| quest_done, &|_| true);
            assert_eq!(result.err(), expected);
        }
    }

    #[test]
    fn test_stats_income_and_upkeep_reflect_buildings_and_present_paid_staff() {
        let Some(def) = keep() else {
            return assert!(keep().is_some());
        };
        let mut state = StrongholdState::found(&def, 1);
        state.tiers.insert(id("gate"), 1);
        let steward = AgentRef::Specialist(id("s"));
        state.specialists.insert(id("s"));
        state
            .assignments
            .insert(StaffRole::Steward, steward.clone());
        assert_eq!(state.stats(&def, &ModifierRule::default()).security, 4);
        assert_eq!(state.stats(&def, &ModifierRule::default()).economy, 6);
        // stipend 10 + 6 economy * 3 + building 7, and rent on day 7.
        assert_eq!(state.daily_income(&def, 6, &ModifierRule::default()), 35);
        assert_eq!(state.daily_income(&def, 7, &ModifierRule::default()), 85);
        assert_eq!(state.daily_upkeep(&def), 5);
        state.in_arrears = true;
        assert_eq!(
            state.stats(&def, &ModifierRule::default()).economy,
            2,
            "unpaid staff give nothing"
        );
        state.in_arrears = false;
        state.missions.push(ActiveMission {
            mission_id: id("m"),
            agent: steward,
            complete_at: 10,
        });
        assert_eq!(
            state.stats(&def, &ModifierRule::default()).economy,
            2,
            "absent staff give nothing"
        );
    }

    #[test]
    fn test_companion_rating_follows_the_campaign_modifier_rule()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::classes::ClassDatabase;
        use crate::races::RaceDatabase;
        use crate::stats::Stats;
        use crate::types::{EntityUid, WorldPos};
        let classes = ClassDatabase::from_ron(r#"[(id: "k", name: "K", hit_die: 10)]"#)?;
        let races = RaceDatabase::from_ron(r#"[(id: "h", name: "H")]"#)?;
        let (class, race) = (
            classes.get(&id("k")).ok_or("class")?,
            races.get(&id("h")).ok_or("race")?,
        );
        let mut stats = Stats::default();
        stats.might.current = 18;
        let sheet = crate::character::CharacterSheet::create(id("c"), "C", class, race, stats);
        let level = sheet.level;
        let character = Character {
            uid: EntityUid::new(),
            id: id("c"),
            name: "C".to_string(),
            model_id: id("m"),
            hp: 1,
            max_hp: 1,
            portrait_color: [0.0; 3],
            equipment: BTreeMap::new(),
            position: WorldPos::default(),
            yaw_rad: 0.0,
            stealth_modifier: 0,
            sheet: Some(sheet),
            conditions: Vec::new(),
            sex: crate::character::Sex::default(),
            portrait_path: None,
            description: String::new(),
            lore: None,
        };
        let none = ModifierRule {
            base: 10,
            divisor: 0,
        };
        let steep = ModifierRule {
            base: 10,
            divisor: 1,
        };
        let base = 1 + level / 2;
        assert_eq!(
            companion_rating(&character, StaffRole::Marshal, &ModifierRule::default()),
            base + 4
        );
        assert_eq!(
            companion_rating(&character, StaffRole::Marshal, &none),
            base
        );
        assert_eq!(
            companion_rating(&character, StaffRole::Marshal, &steep),
            base + 8
        );
        Ok(())
    }
}
