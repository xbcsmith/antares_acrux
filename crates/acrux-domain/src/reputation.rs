// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Faction reputation and campaign-wide story flags.

use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Lowest reputation a faction can hold.
pub const MIN_REPUTATION: i16 = -100;

/// Highest reputation a faction can hold.
pub const MAX_REPUTATION: i16 = 100;

/// The party's standing with each faction; unknown factions are neutral (`0`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReputationStore {
    factions: BTreeMap<ContentId, i16>,
}

impl ReputationStore {
    /// Standing with `faction`.
    #[must_use]
    pub fn get(&self, faction: &ContentId) -> i16 {
        self.factions.get(faction).copied().unwrap_or(0)
    }

    /// Adds `delta`, clamped to `[MIN_REPUTATION, MAX_REPUTATION]`, and returns
    /// the new standing.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::reputation::ReputationStore;
    /// use acrux_domain::types::ContentId;
    ///
    /// let guard = ContentId::new("town_guard")?;
    /// let mut store = ReputationStore::default();
    /// assert_eq!(store.change(&guard, 500), 100);
    /// # Ok::<(), acrux_domain::types::ContentIdError>(())
    /// ```
    pub fn change(&mut self, faction: &ContentId, delta: i16) -> i16 {
        let value = self
            .get(faction)
            .saturating_add(delta)
            .clamp(MIN_REPUTATION, MAX_REPUTATION);
        self.factions.insert(faction.clone(), value);
        value
    }
}

/// Named boolean story flags; a flag that was never set reads as `false`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GlobalFlags {
    set: BTreeSet<String>,
}

impl GlobalFlags {
    /// Current value of `flag`.
    #[must_use]
    pub fn get(&self, flag: &str) -> bool {
        self.set.contains(flag)
    }

    /// Sets or clears `flag`.
    pub fn set(&mut self, flag: &str, value: bool) {
        if value {
            self.set.insert(flag.to_owned());
        } else {
            self.set.remove(flag);
        }
    }
}
