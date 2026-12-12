// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The authoritative stronghold state machine: queries and player commands.
//!
//! Game time drives income, upkeep, construction, research, missions, and
//! sieges in [`time`]; [`siege`] fights and settles attacks on the keep.

mod siege;
mod time;

#[cfg(test)]
mod tests;

use crate::Simulation;
use crate::economy::inventory_event;
use crate::movement::MovementWorld;
use crate::orders::formation_targets;
use crate::simulation::rejected;
use acrux_domain::party::MAX_PARTY_SIZE;
use acrux_domain::stronghold::{
    ActiveMission, AgentRef, ConstructionProject, MINUTES_PER_DAY, ResearchOrder, StaffRole,
    StrongholdDefinition, StrongholdState, StrongholdStats, total_minutes,
};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::economy::EconomyEvent;
use acrux_protocol::stronghold::{StrongholdCommand, StrongholdEvent};

/// The day a [`total_minutes`] value falls on.
fn day_of(minutes: u64) -> u32 {
    u32::try_from(minutes / MINUTES_PER_DAY + 1).unwrap_or(u32::MAX)
}

fn event(event: StrongholdEvent) -> GameEvent {
    GameEvent::Stronghold(event)
}

impl Simulation {
    /// The campaign's stronghold definition, if it has one.
    #[must_use]
    pub fn stronghold_definition(&self) -> Option<&StrongholdDefinition> {
        self.rules.stronghold.as_ref()
    }

    /// The stronghold's saved state, once the campaign's rules define one.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).stronghold().is_none());
    /// ```
    #[must_use]
    pub fn stronghold(&self) -> Option<&StrongholdState> {
        (self.rules.stronghold.is_some() && self.stronghold.founded).then_some(&self.stronghold)
    }

    /// Current statistics; all zero without a stronghold.
    #[must_use]
    pub fn stronghold_stats(&self) -> StrongholdStats {
        self.stronghold_definition()
            .map_or_else(StrongholdStats::default, |d| {
                self.stronghold.stats(d, &self.rules.levels.system.modifier)
            })
    }

    /// Tier of one building, or the highest tier of any when `slot` is `None`.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert_eq!(Simulation::new(1).stronghold_tier(None), 0);
    /// ```
    #[must_use]
    pub fn stronghold_tier(&self, slot: Option<&ContentId>) -> u32 {
        slot.map_or_else(
            || self.stronghold.highest_tier(),
            |s| self.stronghold.tier(s),
        )
    }

    /// Whether the party is in the stronghold's hub area.
    #[must_use]
    pub fn at_stronghold(&self) -> bool {
        self.stronghold_definition()
            .is_some_and(|d| self.current_area() == Some(&d.hub_area))
    }

    /// Attack and armor class bonuses standing buildings give the party.
    pub(crate) fn stronghold_party_bonus(&self) -> (i32, i32) {
        let Some(definition) = self.stronghold_definition() else {
            return (0, 0);
        };
        self.stronghold
            .built_tiers(definition)
            .fold((0, 0), |(attack, armor), t| {
                (
                    attack + t.bonuses.party_attack_bonus,
                    armor + t.bonuses.party_armor_class_bonus,
                )
            })
    }

    /// Sets up the state the first time a campaign with a stronghold loads.
    pub(crate) fn found_stronghold(&mut self) {
        if !self.stronghold.founded
            && let Some(definition) = &self.rules.stronghold
        {
            self.stronghold = StrongholdState::found(definition, self.time.day);
        }
    }

    pub(crate) fn treasury_event(&self) -> GameEvent {
        event(StrongholdEvent::TreasuryChanged {
            treasury: self.stronghold.treasury,
            resources: self.stronghold.resources.clone(),
        })
    }

    pub(crate) fn handle_stronghold(
        &mut self,
        command: StrongholdCommand,
        world: &dyn MovementWorld,
        events: &mut Vec<GameEvent>,
    ) {
        if self.combat_active() || self.dialogue_active() {
            events.push(rejected("not while fighting or talking"));
            return;
        }
        let before = self.stronghold_stats();
        let mut out = Vec::new();
        match self.run_stronghold(command, world, &mut out) {
            Ok(()) => {
                events.append(&mut out);
                let stats = self.stronghold_stats();
                if stats != before {
                    events.push(event(StrongholdEvent::StatsChanged { stats }));
                }
            }
            Err(reason) => events.push(rejected(&reason)),
        }
    }

    /// Applies one command. Every check precedes every change, so a refusal
    /// leaves the game untouched.
    fn run_stronghold(
        &mut self,
        command: StrongholdCommand,
        world: &dyn MovementWorld,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let rules = std::sync::Arc::clone(&self.rules);
        let Some(def) = rules.stronghold.as_ref() else {
            return Err("this campaign has no stronghold".to_string());
        };
        use StrongholdCommand as C;
        match command {
            C::Deposit { amount } => self.deposit(amount, out),
            C::Withdraw { amount } => self.withdraw(amount, out),
            C::StartUpgrade { slot_id } => self.start_upgrade(def, &slot_id, out),
            C::HireSpecialist { specialist_id } => self.hire(def, &specialist_id, out),
            C::DismissSpecialist { specialist_id } => self.dismiss(def, &specialist_id, out),
            C::AssignRole { role, agent } => self.assign_role(role, agent, out),
            C::Bench { member } => self.bench(member, out),
            C::Recall { character_id } => self.recall(&character_id, world, out),
            C::DispatchMission { mission_id, agent } => {
                self.dispatch_mission(def, &mission_id, agent, out)
            }
            C::QueueResearch { recipe_id } => self.queue_research(def, &recipe_id, out),
            C::CollectStash => self.collect_stash(out),
            C::TriggerSiege { siege_id } => self.trigger_siege(siege_id.as_ref(), out),
        }
    }

    fn unmet_prerequisite(
        &self,
        prerequisites: &[acrux_domain::stronghold::StrongholdPrerequisite],
    ) -> Option<String> {
        self.stronghold.unmet(
            prerequisites,
            &|quest| self.quest_log().is_completed(quest),
            &|flag| self.flags().get(flag),
        )
    }

    fn set_party_gold(&mut self, gold: u64, out: &mut Vec<GameEvent>) {
        if let Some(party) = &mut self.party {
            party.gold = gold;
            out.push(GameEvent::Economy(EconomyEvent::GoldChanged { gold }));
        }
    }

    fn log_gold(&mut self, description: String, gold_delta: i64) {
        let day = self.time.day;
        self.stronghold.record(day, description, gold_delta);
    }

    fn deposit(&mut self, amount: u64, out: &mut Vec<GameEvent>) -> Result<(), String> {
        let held = self.party.as_ref().ok_or("there is no party")?.gold;
        if amount == 0 || amount > held {
            return Err("the party does not have that much gold".to_string());
        }
        self.set_party_gold(held - amount, out);
        self.stronghold.treasury = self.stronghold.treasury.saturating_add(amount);
        self.log_gold(
            "Deposit".to_string(),
            i64::try_from(amount).unwrap_or(i64::MAX),
        );
        out.push(self.treasury_event());
        Ok(())
    }

    fn withdraw(&mut self, amount: u64, out: &mut Vec<GameEvent>) -> Result<(), String> {
        let held = self.party.as_ref().ok_or("there is no party")?.gold;
        if amount == 0 || amount > self.stronghold.treasury {
            return Err("the treasury does not have that much gold".to_string());
        }
        self.stronghold.treasury -= amount;
        self.set_party_gold(held.saturating_add(amount), out);
        self.log_gold(
            "Withdrawal".to_string(),
            -i64::try_from(amount).unwrap_or(i64::MAX),
        );
        out.push(self.treasury_event());
        Ok(())
    }

    fn start_upgrade(
        &mut self,
        def: &StrongholdDefinition,
        slot_id: &ContentId,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let (tier, build) = self
            .stronghold
            .check_upgrade(
                def,
                slot_id,
                &|quest| self.quest_log().is_completed(quest),
                &|flag| self.flags().get(flag),
            )
            .map_err(|e| e.to_string())?;
        self.stronghold
            .pay(build.gold_cost, &build.resource_cost)
            .map_err(|e| e.to_string())?;
        let complete_at = total_minutes(self.time) + u64::from(build.build_days) * MINUTES_PER_DAY;
        self.stronghold.projects.push(ConstructionProject {
            slot: slot_id.clone(),
            tier,
            complete_at,
        });
        self.log_gold(format!("Began {}", build.name), -i64::from(build.gold_cost));
        out.push(event(StrongholdEvent::ConstructionStarted {
            slot_id: slot_id.clone(),
            tier,
            complete_day: day_of(complete_at),
        }));
        out.push(self.treasury_event());
        Ok(())
    }

    fn hire(
        &mut self,
        def: &StrongholdDefinition,
        id: &ContentId,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let specialist = def.specialist(id).ok_or("there is no such specialist")?;
        if self.stronghold.specialists.contains(id) {
            return Err(format!("{} is already hired", specialist.name));
        }
        if let Some(missing) = self.unmet_prerequisite(&specialist.prerequisites) {
            return Err(format!("requirement not met: {missing}"));
        }
        self.stronghold
            .pay(specialist.hire_cost, &Default::default())
            .map_err(|e| e.to_string())?;
        self.stronghold.specialists.insert(id.clone());
        self.log_gold(
            format!("Hired {}", specialist.name),
            -i64::from(specialist.hire_cost),
        );
        out.push(event(StrongholdEvent::SpecialistHired {
            specialist_id: id.clone(),
        }));
        out.push(self.treasury_event());
        Ok(())
    }

    fn dismiss(
        &mut self,
        def: &StrongholdDefinition,
        id: &ContentId,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let agent = AgentRef::Specialist(id.clone());
        if self.stronghold.on_mission(&agent) {
            return Err("that specialist is away on a mission".to_string());
        }
        if !self.stronghold.specialists.remove(id) {
            return Err("that specialist is not employed".to_string());
        }
        self.stronghold.assignments.retain(|_, a| *a != agent);
        let name = def.specialist(id).map_or(id.as_str(), |s| s.name.as_str());
        self.log_gold(format!("Dismissed {name}"), 0);
        out.push(event(StrongholdEvent::SpecialistDismissed {
            specialist_id: id.clone(),
        }));
        Ok(())
    }

    fn assign_role(
        &mut self,
        role: StaffRole,
        agent: Option<AgentRef>,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        match &agent {
            Some(agent) => {
                if !self.stronghold.has_agent(agent) {
                    return Err("only benched companions and hired staff can serve".to_string());
                }
                // One post each.
                self.stronghold.assignments.retain(|_, a| a != agent);
                self.stronghold.assignments.insert(role, agent.clone());
            }
            None => {
                self.stronghold.assignments.remove(&role);
            }
        }
        out.push(event(StrongholdEvent::RoleAssigned { role, agent }));
        Ok(())
    }

    fn require_hub(&self) -> Result<(), String> {
        if self.at_stronghold() {
            Ok(())
        } else {
            Err("the party must be at the stronghold".to_string())
        }
    }

    fn bench(&mut self, uid: EntityUid, out: &mut Vec<GameEvent>) -> Result<(), String> {
        self.require_hub()?;
        let party = self.party.as_mut().ok_or("there is no party")?;
        let previous_lead = party.lead_member_uid();
        let member = party.remove_member(uid).map_err(|e| e.to_string())?;
        let lead = party.lead_member_uid();
        self.orders.remove(&uid);
        self.velocities.remove(&uid);
        self.follow_cooldowns.remove(&uid);
        self.held.remove(&uid);
        self.occupied_triggers.retain(|(_, who)| *who != uid);
        if previous_lead != lead {
            self.steer = [0.0; 2];
            self.cancel_pending(out);
            out.push(GameEvent::LeadChanged { entity_uid: lead });
        }
        out.push(event(StrongholdEvent::BenchChanged {
            member: uid,
            character_id: member.id.clone(),
            benched: true,
        }));
        self.stronghold.bench.push(member);
        Ok(())
    }

    fn recall(
        &mut self,
        id: &ContentId,
        world: &dyn MovementWorld,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        self.require_hub()?;
        let agent = AgentRef::Companion(id.clone());
        if self.stronghold.on_mission(&agent) {
            return Err("that companion is away on a mission".to_string());
        }
        let index = self
            .stronghold
            .bench
            .iter()
            .position(|c| &c.id == id)
            .ok_or("that companion is not at the keep")?;
        let party = self.party.as_mut().ok_or("there is no party")?;
        let count = party.members().len();
        if count >= MAX_PARTY_SIZE {
            return Err("the party is full".to_string());
        }
        let (position, yaw) = (party.lead().position, party.lead().yaw_rad);
        let mut member = self.stronghold.bench[index].clone();
        member.position = formation_targets(world, self.formation, position, yaw, count)
            .last()
            .and_then(|slot| world.resolve_step(position, slot.x(), slot.z()))
            .unwrap_or(position);
        member.yaw_rad = yaw;
        let uid = member.uid;
        party.add_member(member).map_err(|e| e.to_string())?;
        self.stronghold.bench.remove(index);
        self.stronghold.assignments.retain(|_, a| *a != agent);
        out.push(event(StrongholdEvent::BenchChanged {
            member: uid,
            character_id: id.clone(),
            benched: false,
        }));
        Ok(())
    }

    fn dispatch_mission(
        &mut self,
        def: &StrongholdDefinition,
        id: &ContentId,
        agent: AgentRef,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let mission = def.mission(id).ok_or("there is no such mission")?;
        if !self.stronghold.has_agent(&agent) || self.stronghold.on_mission(&agent) {
            return Err("that agent is not free".to_string());
        }
        if self.stronghold.missions.iter().any(|m| &m.mission_id == id) {
            return Err("that mission is already under way".to_string());
        }
        if !mission.repeatable && self.stronghold.completed_missions.contains(id) {
            return Err("that mission is already done".to_string());
        }
        if let Some(missing) = self.unmet_prerequisite(&mission.prerequisites) {
            return Err(format!("requirement not met: {missing}"));
        }
        self.stronghold
            .pay(mission.gold_cost, &Default::default())
            .map_err(|e| e.to_string())?;
        let complete_at = total_minutes(self.time) + u64::from(mission.days) * MINUTES_PER_DAY;
        self.stronghold.missions.push(ActiveMission {
            mission_id: id.clone(),
            agent: agent.clone(),
            complete_at,
        });
        self.log_gold(
            format!("Sent on {}", mission.name),
            -i64::from(mission.gold_cost),
        );
        out.push(event(StrongholdEvent::MissionDispatched {
            mission_id: id.clone(),
            agent,
            return_day: day_of(complete_at),
        }));
        out.push(self.treasury_event());
        Ok(())
    }

    fn queue_research(
        &mut self,
        def: &StrongholdDefinition,
        id: &ContentId,
        out: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let recipe = def.recipe(id).ok_or("there is no such recipe")?;
        if self
            .stronghold
            .stats(def, &self.rules.levels.system.modifier)
            .research
            < recipe.min_research
        {
            return Err(format!("needs research {}", recipe.min_research));
        }
        if let Some(missing) = self.unmet_prerequisite(&recipe.prerequisites) {
            return Err(format!("requirement not met: {missing}"));
        }
        self.stronghold
            .pay(recipe.gold_cost, &recipe.resource_cost)
            .map_err(|e| e.to_string())?;
        // Orders are worked one at a time.
        let now = total_minutes(self.time);
        let start = self
            .stronghold
            .research
            .last()
            .map_or(now, |o| o.complete_at.max(now));
        let complete_at = start + u64::from(recipe.days) * MINUTES_PER_DAY;
        self.stronghold.research.push(ResearchOrder {
            recipe_id: id.clone(),
            complete_at,
        });
        self.log_gold(
            format!("Ordered {}", recipe.name),
            -i64::from(recipe.gold_cost),
        );
        out.push(event(StrongholdEvent::ResearchQueued {
            recipe_id: id.clone(),
            complete_day: day_of(complete_at),
        }));
        out.push(self.treasury_event());
        Ok(())
    }

    /// Moves whatever fits from the stash into backpacks.
    fn collect_stash(&mut self, out: &mut Vec<GameEvent>) -> Result<(), String> {
        if self.stronghold.stash.is_empty() {
            return Err("the stash is empty".to_string());
        }
        let party = self.party.as_mut().ok_or("there is no party")?;
        let mut taken = Vec::new();
        let mut changed = std::collections::BTreeSet::new();
        self.stronghold.stash.retain(|item| {
            let owner = party.members_mut().iter_mut().find_map(|m| {
                let sheet = m.sheet.as_mut()?;
                sheet.inventory.add(item.clone(), 0).ok().map(|()| m.uid)
            });
            match owner {
                Some(uid) => {
                    changed.insert(uid);
                    taken.push(item.clone());
                    false
                }
                None => true,
            }
        });
        if taken.is_empty() {
            return Err("nobody has room to carry anything".to_string());
        }
        for member in party.members().iter().filter(|m| changed.contains(&m.uid)) {
            out.extend(inventory_event(member).map(GameEvent::Economy));
        }
        out.push(event(StrongholdEvent::StashCollected { items: taken }));
        Ok(())
    }
}
