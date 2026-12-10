// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Stronghold management commands and events (Phase 7).

use acrux_domain::stronghold::{AgentRef, StaffRole, StrongholdStats};
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Commands that manage the stronghold.
///
/// # Examples
///
/// ```
/// use acrux_protocol::stronghold::StrongholdCommand;
///
/// let deposit = StrongholdCommand::Deposit { amount: 50 };
/// let text = ron::to_string(&deposit).expect("serializes");
/// assert_eq!(ron::from_str::<StrongholdCommand>(&text).expect("parses"), deposit);
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StrongholdCommand {
    /// Move party gold into the treasury.
    Deposit {
        /// Gold to move.
        amount: u64,
    },
    /// Move treasury gold to the party.
    Withdraw {
        /// Gold to move.
        amount: u64,
    },
    /// Start building the next tier of a slot.
    StartUpgrade {
        /// Building slot.
        slot_id: ContentId,
    },
    /// Hire a specialist from the treasury.
    HireSpecialist {
        /// Specialist.
        specialist_id: ContentId,
    },
    /// Let a specialist go.
    DismissSpecialist {
        /// Specialist.
        specialist_id: ContentId,
    },
    /// Give a post to an agent, or vacate it with `None`.
    AssignRole {
        /// Post.
        role: StaffRole,
        /// Holder.
        agent: Option<AgentRef>,
    },
    /// Leave a party member at the keep. The party must be in the hub area.
    Bench {
        /// Party member.
        member: EntityUid,
    },
    /// Bring a benched companion back. The party must be in the hub area.
    Recall {
        /// Authored character id.
        character_id: ContentId,
    },
    /// Send an agent on a mission.
    DispatchMission {
        /// Mission.
        mission_id: ContentId,
        /// Who goes.
        agent: AgentRef,
    },
    /// Add a crafting or research order to the queue.
    QueueResearch {
        /// Recipe.
        recipe_id: ContentId,
    },
    /// Move finished goods from the stash into party backpacks.
    CollectStash,
    /// Announce a siege now; `None` picks the first one defined.
    TriggerSiege {
        /// Siege.
        siege_id: Option<ContentId>,
    },
}

/// How a siege ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiegeOutcome {
    /// The keep held.
    Repelled,
    /// The keep was sacked.
    Sacked,
}

/// A monster that appeared for a siege.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SiegeSpawn {
    /// Runtime identifier.
    pub uid: EntityUid,
    /// Monster in `monsters.ron`.
    pub monster_id: ContentId,
    /// Where it stands.
    pub position: WorldPos,
    /// Facing yaw in radians.
    pub yaw_rad: f32,
}

/// Changes to the stronghold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StrongholdEvent {
    /// Treasury gold or resources changed.
    TreasuryChanged {
        /// Gold held.
        treasury: u64,
        /// Resources held.
        resources: BTreeMap<ContentId, u32>,
    },
    /// Construction began.
    ConstructionStarted {
        /// Building slot.
        slot_id: ContentId,
        /// Tier being built.
        tier: u32,
        /// Day it is expected to finish.
        complete_day: u32,
    },
    /// A tier was finished; hosts swap the building model.
    ConstructionCompleted {
        /// Building slot.
        slot_id: ContentId,
        /// Tier now standing.
        tier: u32,
    },
    /// A siege knocked a building down a tier; hosts swap the model.
    BuildingDamaged {
        /// Building slot.
        slot_id: ContentId,
        /// Tier now standing.
        tier: u32,
    },
    /// A member moved to the keep or back; hosts add or remove the avatar.
    BenchChanged {
        /// Runtime identifier of the member.
        member: EntityUid,
        /// Authored character id.
        character_id: ContentId,
        /// `true` when the member now waits at the keep.
        benched: bool,
    },
    /// A specialist was hired.
    SpecialistHired {
        /// Specialist.
        specialist_id: ContentId,
    },
    /// A specialist left.
    SpecialistDismissed {
        /// Specialist.
        specialist_id: ContentId,
    },
    /// A post changed hands.
    RoleAssigned {
        /// Post.
        role: StaffRole,
        /// New holder.
        agent: Option<AgentRef>,
    },
    /// A statistic changed.
    StatsChanged {
        /// New statistics.
        stats: StrongholdStats,
    },
    /// A day's income and upkeep were applied.
    DayProcessed {
        /// Game day.
        day: u32,
        /// Gold earned.
        income: u64,
        /// Gold paid.
        upkeep: u64,
        /// Whether the treasury could not cover the upkeep.
        in_arrears: bool,
    },
    /// An agent left on a mission.
    MissionDispatched {
        /// Mission.
        mission_id: ContentId,
        /// Who went.
        agent: AgentRef,
        /// Day they are expected back.
        return_day: u32,
    },
    /// An agent returned.
    MissionResolved {
        /// Mission.
        mission_id: ContentId,
        /// Who went.
        agent: AgentRef,
        /// Whether it succeeded.
        success: bool,
    },
    /// A research order was queued.
    ResearchQueued {
        /// Recipe.
        recipe_id: ContentId,
        /// Day it is expected to finish.
        complete_day: u32,
    },
    /// A research order finished and its goods are in the stash.
    ResearchCompleted {
        /// Recipe.
        recipe_id: ContentId,
        /// Item produced.
        item_id: ContentId,
        /// Units produced.
        quantity: u32,
    },
    /// Goods moved from the stash to the party.
    StashCollected {
        /// Items moved.
        items: Vec<ContentId>,
    },
    /// A siege is coming.
    SiegeAnnounced {
        /// Siege.
        siege_id: ContentId,
        /// Day it resolves on its own.
        deadline_day: u32,
    },
    /// The attackers arrived with the party present; hosts spawn their models.
    SiegeStarted {
        /// Siege.
        siege_id: ContentId,
        /// Monsters spawned.
        attackers: Vec<SiegeSpawn>,
    },
    /// A siege ended.
    SiegeResolved {
        /// Siege.
        siege_id: ContentId,
        /// Result.
        outcome: SiegeOutcome,
        /// Treasury gold lost.
        gold_lost: u64,
    },
}
