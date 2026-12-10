// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! View-model of the stronghold management screen: the rows it shows, built
//! from the simulation by [`stronghold_view`].

mod build;

pub use build::stronghold_view;

use acrux_domain::stronghold::{AgentRef, StaffRole, StrongholdStats};
use acrux_domain::types::{ContentId, EntityUid};

/// Gold the treasury buttons move until the player chooses otherwise.
pub const DEFAULT_TREASURY_AMOUNT: u64 = 50;

/// Which part of the stronghold screen is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StrongholdTab {
    /// Statistics, stores, and urgent matters.
    #[default]
    Overview,
    /// Buildings and research orders.
    Construction,
    /// Posts, specialists, and the roster.
    Roster,
    /// Missions, sieges, and the stash.
    Missions,
    /// The treasury and its log.
    Treasury,
}

impl StrongholdTab {
    /// Every tab in screen order.
    pub const ALL: [Self; 5] = [
        Self::Overview,
        Self::Construction,
        Self::Roster,
        Self::Missions,
        Self::Treasury,
    ];

    /// Tab label.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_client::screens::StrongholdTab;
    ///
    /// assert_eq!(StrongholdTab::Roster.title(), "Advisors & Roster");
    /// ```
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Construction => "Construction & Upgrades",
            Self::Roster => "Advisors & Roster",
            Self::Missions => "Missions & Events",
            Self::Treasury => "Treasury Log",
        }
    }
}

/// The next tier a building can be raised to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextTierRow {
    /// Tier name.
    pub name: String,
    /// Gold and resource cost.
    pub cost: String,
    /// Game days of construction.
    pub days: u32,
    /// Prerequisites with whether each is met.
    pub prerequisites: Vec<(String, bool)>,
}

/// How far along a construction project is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstructionProgress {
    /// Completed share in `[0, 1]`.
    pub fraction: f32,
    /// Whole days left, rounded up.
    pub days_left: u32,
}

/// One building slot.
#[derive(Debug, Clone, PartialEq)]
pub struct BuildingRow {
    /// Slot.
    pub slot_id: ContentId,
    /// Slot name.
    pub name: String,
    /// Built tier, 0 when ruined.
    pub tier: u32,
    /// Highest tier.
    pub max_tier: u32,
    /// Name of what stands there now.
    pub standing: String,
    /// The next tier, if any.
    pub next: Option<NextTierRow>,
    /// Whether construction may start, else why not.
    pub upgrade: Result<(), String>,
    /// Work under way.
    pub progress: Option<ConstructionProgress>,
}

/// One hirable specialist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecialistRow {
    /// Specialist.
    pub id: ContentId,
    /// Name.
    pub name: String,
    /// Trained post.
    pub role: StaffRole,
    /// Skill rating.
    pub rating: u32,
    /// Gold to hire.
    pub hire_cost: u32,
    /// Gold per day.
    pub upkeep: u32,
    /// Already employed.
    pub hired: bool,
    /// Whether the hire or dismissal is allowed, else why not.
    pub gate: Result<(), String>,
}

/// Someone who could hold a post or go on a mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChoice {
    /// Who.
    pub agent: AgentRef,
    /// Name.
    pub name: String,
    /// Rating for the post in question.
    pub rating: u32,
}

/// One advisor post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleRow {
    /// Post.
    pub role: StaffRole,
    /// Holder's name, `None` when vacant.
    pub holder: Option<String>,
    /// Everyone quartered at the keep.
    pub candidates: Vec<AgentChoice>,
}

/// A party member who might stay at the keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartyRow {
    /// Runtime identifier.
    pub uid: EntityUid,
    /// Name.
    pub name: String,
    /// Whether benching is allowed, else why not.
    pub gate: Result<(), String>,
}

/// A companion quartered at the keep.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchRow {
    /// Authored character id.
    pub character_id: ContentId,
    /// Name.
    pub name: String,
    /// Away on a mission.
    pub away: bool,
    /// Whether recall is allowed, else why not.
    pub gate: Result<(), String>,
}

/// One mission.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissionRow {
    /// Mission.
    pub id: ContentId,
    /// Name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Length, cost, and difficulty.
    pub terms: String,
    /// Who is away on it and for how many days.
    pub active: Option<(String, u32)>,
    /// Whether it may be dispatched, else why not.
    pub gate: Result<(), String>,
    /// Free agents.
    pub candidates: Vec<AgentChoice>,
}

/// One crafting or research recipe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecipeRow {
    /// Recipe.
    pub id: ContentId,
    /// Name.
    pub name: String,
    /// Cost, days, and required research.
    pub terms: String,
    /// Whether it may be queued, else why not.
    pub gate: Result<(), String>,
}

/// A queued research order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueRow {
    /// Recipe name.
    pub name: String,
    /// Whole days left, rounded up.
    pub days_left: u32,
}

/// The siege awaiting resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiegeStatus {
    /// Siege name.
    pub name: String,
    /// Day it resolves without the party.
    pub deadline_day: u32,
    /// Being fought now.
    pub engaged: bool,
}

/// One treasury log line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerRow {
    /// Game day.
    pub day: u32,
    /// What happened.
    pub description: String,
    /// Change to the treasury.
    pub gold_delta: i64,
}

/// Everything the stronghold screen shows.
#[derive(Debug, Clone, PartialEq)]
pub struct StrongholdView {
    /// Stronghold name.
    pub name: String,
    /// Whether the party is in the hub area.
    pub at_keep: bool,
    /// Current game day.
    pub day: u32,
    /// Treasury gold.
    pub treasury: u64,
    /// Party gold.
    pub party_gold: u64,
    /// Resources held.
    pub resources: Vec<(String, u32)>,
    /// Statistics.
    pub stats: StrongholdStats,
    /// Gold expected tomorrow.
    pub income: u64,
    /// Gold owed daily.
    pub upkeep: u64,
    /// Upkeep could not be paid.
    pub in_arrears: bool,
    /// Buildings.
    pub buildings: Vec<BuildingRow>,
    /// Advisor posts.
    pub roles: Vec<RoleRow>,
    /// Specialists.
    pub specialists: Vec<SpecialistRow>,
    /// Active party.
    pub party: Vec<PartyRow>,
    /// Quartered companions.
    pub bench: Vec<BenchRow>,
    /// Missions.
    pub missions: Vec<MissionRow>,
    /// Recipes.
    pub recipes: Vec<RecipeRow>,
    /// Research queue.
    pub queue: Vec<QueueRow>,
    /// Stash contents by item name.
    pub stash: Vec<(String, usize)>,
    /// Whether the stash can be collected, else why not.
    pub collect: Result<(), String>,
    /// Pending siege.
    pub siege: Option<SiegeStatus>,
    /// Treasury log, newest first.
    pub ledger: Vec<LedgerRow>,
}
