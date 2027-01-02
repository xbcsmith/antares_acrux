// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The serializable state of a running game.

use acrux_domain::conditions::ActiveSpells;
use acrux_domain::formation::{FormationKind, PartyFollowMode};
use acrux_domain::inventory::Inventory;
use acrux_domain::npc::MerchantState;
use acrux_domain::party::Party;
use acrux_domain::quest::QuestLog;
use acrux_domain::reputation::{GlobalFlags, ReputationStore};
use acrux_domain::types::{ContentId, EntityUid, GameTime};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Current save format version. Loading any other version is refused.
pub const SAVE_VERSION: u32 = 1;

/// The position of the deterministic random stream.
///
/// # Examples
///
/// ```
/// use acrux_protocol::snapshot::RngState;
///
/// let state = RngState { seed: [7; 32], word_pos: [0, 4] };
/// assert_eq!(state.word_pos[1], 4);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RngState {
    /// `ChaCha8` seed.
    pub seed: [u8; 32],
    /// Words already consumed as `[high, low]` 64-bit halves (RON has no `u128`).
    pub word_pos: [u64; 2],
}

/// How a door was left.
///
/// # Examples
///
/// ```
/// use acrux_protocol::snapshot::SavedDoor;
///
/// let door = SavedDoor { open: true, locked: false };
/// assert!(door.open);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedDoor {
    /// Standing open.
    pub open: bool,
    /// Locked.
    pub locked: bool,
}

/// Everything needed to resume a game.
///
/// # Examples
///
/// ```
/// use acrux_protocol::snapshot::{GameSnapshot, SAVE_VERSION};
///
/// let text = ron::to_string(&SAVE_VERSION).expect("serializes");
/// assert_eq!(text, "1");
/// let _ = std::mem::size_of::<GameSnapshot>();
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GameSnapshot {
    /// Format version, see [`SAVE_VERSION`].
    pub version: u32,
    /// RFC-3339 UTC timestamp of the save.
    pub saved_at: String,
    /// Area the party was in.
    pub area_id: Option<ContentId>,
    /// Game clock.
    pub time: GameTime,
    /// Random stream position.
    pub rng: RngState,
    /// The party with sheets, conditions, positions, and gold.
    pub party: Option<Party>,
    /// Companion formation.
    pub formation: FormationKind,
    /// Companion follow mode.
    pub follow_mode: PartyFollowMode,
    /// Runtime merchant stock keyed by NPC.
    pub merchants: BTreeMap<ContentId, MerchantState>,
    /// Container contents keyed by container uid.
    pub containers: BTreeMap<EntityUid, Inventory>,
    /// Changed area containers keyed by area and authored id.
    #[serde(default)]
    pub stored_containers: BTreeMap<String, Inventory>,
    /// Defeated area actors keyed by area and authored id.
    #[serde(default)]
    pub defeated: BTreeSet<String>,
    /// Doors as they were left, keyed by area and authored id.
    #[serde(default)]
    pub doors: BTreeMap<String, SavedDoor>,
    /// Running party buffs.
    pub active_spells: ActiveSpells,
    /// Quest progress.
    pub quest_log: QuestLog,
    /// Global story flags.
    pub flags: GlobalFlags,
    /// Faction standing.
    pub reputation: ReputationStore,
    /// An open combat encounter serialized by the combat module as RON, or
    /// `None` when the party is exploring.
    pub combat: Option<String>,
    /// Companion approvals, banter record, and seen camp scenes. Absent in
    /// older saves.
    #[serde(default)]
    pub companions: acrux_domain::companion::CompanionProgress,
    /// Stronghold treasury, buildings, staff, queues, and sieges. Absent in
    /// older saves.
    #[serde(default)]
    pub stronghold: acrux_domain::stronghold::StrongholdState,
    /// Characters waiting at inns. Absent in older saves.
    #[serde(default)]
    pub lodgers: Vec<Lodger>,
    /// The player's own key map, when they changed any key. `None` means the
    /// campaign's key map. Absent in older saves.
    #[serde(default)]
    pub key_map: Option<acrux_domain::config::KeyMap>,
    /// Bodies of slain area monsters keyed by area and authored id. Absent in
    /// older saves.
    #[serde(default)]
    pub bodies: BTreeMap<String, SavedBody>,
    /// Auto-recorded chronicle entries, tracked quest, and player notes. Absent
    /// in older saves.
    #[serde(default)]
    pub journal: acrux_domain::journal::JournalLog,
    /// Persistent fog-of-war exploration memory and player map pins. Absent in
    /// older saves.
    #[serde(default)]
    pub automap: acrux_domain::automap::AutomapMemory,
}

/// A slain monster's body, remembered by the area it lies in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedBody {
    /// Name shown for the body.
    pub name: String,
    /// Where it lies.
    pub position: acrux_domain::types::WorldPos,
    /// Coin still on it.
    pub gold: u32,
    /// Gems still on it.
    pub gems: u32,
    /// Items still on it.
    pub items: acrux_domain::inventory::Inventory,
}

/// A character waiting at an inn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lodger {
    /// Innkeeper they wait with.
    pub innkeeper_id: ContentId,
    /// The character, as they left.
    pub member: acrux_domain::party::Character,
}
