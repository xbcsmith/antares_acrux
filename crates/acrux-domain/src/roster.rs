// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! The 18-slot roster of recruited characters and where each one is.

use crate::character::CharacterSheet;
use crate::types::ContentId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum number of recruited characters.
pub const MAX_ROSTER_SIZE: usize = 18;
/// Maximum number of them travelling in the party.
pub const MAX_ACTIVE_MEMBERS: usize = 6;

/// Where a roster character currently is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CharacterLocation {
    /// Travelling with the party.
    InParty,
    /// Waiting at an inn.
    AtInn(ContentId),
    /// Waiting to be recruited in an area.
    OnMap(ContentId),
}

/// One roster slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RosterEntry {
    /// The character.
    pub sheet: CharacterSheet,
    /// Where they are.
    pub location: CharacterLocation,
}

/// Errors produced by roster changes.
#[derive(Error, Debug, Clone, PartialEq, Eq)]
pub enum RosterError {
    /// All roster slots are used.
    #[error("The roster is full")]
    RosterFull,
    /// The party has no free place.
    #[error("The party is full")]
    PartyFull,
    /// The last member cannot leave.
    #[error("The party cannot be left empty")]
    PartyEmpty,
    /// The identifier is already enrolled.
    #[error("'{0}' is already on the roster")]
    Duplicate(ContentId),
    /// No such character.
    #[error("'{0}' is not on the roster")]
    Unknown(ContentId),
    /// The character is already travelling.
    #[error("'{0}' is already in the party")]
    AlreadyInParty(ContentId),
    /// The character is not travelling.
    #[error("'{0}' is not in the party")]
    NotInParty(ContentId),
    /// The character is waiting somewhere else.
    #[error("'{0}' is not at this location")]
    Elsewhere(ContentId),
}

/// Every character the player has met and can field.
///
/// # Examples
///
/// ```
/// use acrux_domain::roster::Roster;
///
/// assert_eq!(Roster::default().active().count(), 0);
/// ```
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Roster {
    entries: Vec<RosterEntry>,
}

impl Roster {
    /// Enrolls a character.
    ///
    /// # Errors
    ///
    /// Returns [`RosterError`] when full, duplicated, or the party is full.
    pub fn add(
        &mut self,
        sheet: CharacterSheet,
        location: CharacterLocation,
    ) -> Result<(), RosterError> {
        if self.entries.len() >= MAX_ROSTER_SIZE {
            return Err(RosterError::RosterFull);
        }
        if self.get(&sheet.id).is_some() {
            return Err(RosterError::Duplicate(sheet.id));
        }
        if location == CharacterLocation::InParty && self.active().count() >= MAX_ACTIVE_MEMBERS {
            return Err(RosterError::PartyFull);
        }
        self.entries.push(RosterEntry { sheet, location });
        Ok(())
    }

    /// Looks up a character.
    #[must_use]
    pub fn get(&self, id: &ContentId) -> Option<&RosterEntry> {
        self.entries.iter().find(|e| &e.sheet.id == id)
    }

    /// Mutably looks up a character.
    pub fn get_mut(&mut self, id: &ContentId) -> Option<&mut RosterEntry> {
        self.entries.iter_mut().find(|e| &e.sheet.id == id)
    }

    /// Characters travelling in the party, in enrollment order.
    pub fn active(&self) -> impl Iterator<Item = &RosterEntry> {
        self.entries
            .iter()
            .filter(|e| e.location == CharacterLocation::InParty)
    }

    /// Characters waiting at `location`.
    pub fn at<'a>(
        &'a self,
        location: &'a CharacterLocation,
    ) -> impl Iterator<Item = &'a RosterEntry> {
        self.entries.iter().filter(move |e| &e.location == location)
    }

    /// Moves a character waiting at `from` into the party.
    ///
    /// # Errors
    ///
    /// Returns [`RosterError`] when the party is full or the character is not
    /// waiting at `from`.
    pub fn recruit(&mut self, id: &ContentId, from: &CharacterLocation) -> Result<(), RosterError> {
        let full = self.active().count() >= MAX_ACTIVE_MEMBERS;
        let entry = self
            .get_mut(id)
            .ok_or_else(|| RosterError::Unknown(id.clone()))?;
        if entry.location == CharacterLocation::InParty {
            return Err(RosterError::AlreadyInParty(id.clone()));
        }
        if &entry.location != from {
            return Err(RosterError::Elsewhere(id.clone()));
        }
        if full {
            return Err(RosterError::PartyFull);
        }
        entry.location = CharacterLocation::InParty;
        Ok(())
    }

    /// Leaves a party member at an inn.
    ///
    /// # Errors
    ///
    /// Returns [`RosterError`] if the character is not travelling or is the
    /// last member.
    pub fn dismiss(&mut self, id: &ContentId, inn: ContentId) -> Result<(), RosterError> {
        let last = self.active().count() <= 1;
        let entry = self
            .get_mut(id)
            .ok_or_else(|| RosterError::Unknown(id.clone()))?;
        if entry.location != CharacterLocation::InParty {
            return Err(RosterError::NotInParty(id.clone()));
        }
        if last {
            return Err(RosterError::PartyEmpty);
        }
        entry.location = CharacterLocation::AtInn(inn);
        Ok(())
    }

    /// Exchanges a party member for a character waiting at `inn`.
    ///
    /// # Errors
    ///
    /// Returns [`RosterError`] unless `leaving` travels and `joining` waits at
    /// `inn`; nothing changes on error.
    pub fn swap(
        &mut self,
        leaving: &ContentId,
        joining: &ContentId,
        inn: &ContentId,
    ) -> Result<(), RosterError> {
        let here = CharacterLocation::AtInn(inn.clone());
        let out = self
            .get(leaving)
            .ok_or_else(|| RosterError::Unknown(leaving.clone()))?;
        if out.location != CharacterLocation::InParty {
            return Err(RosterError::NotInParty(leaving.clone()));
        }
        let incoming = self
            .get(joining)
            .ok_or_else(|| RosterError::Unknown(joining.clone()))?;
        if incoming.location != here {
            return Err(RosterError::Elsewhere(joining.clone()));
        }
        for entry in &mut self.entries {
            if &entry.sheet.id == leaving {
                entry.location = here.clone();
            } else if &entry.sheet.id == joining {
                entry.location = CharacterLocation::InParty;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classes::ClassDatabase;
    use crate::races::RaceDatabase;
    use crate::stats::Stats;

    #[test]
    fn test_roster_transitions_enforce_party_limits() -> Result<(), Box<dyn std::error::Error>> {
        let classes = ClassDatabase::from_ron(r#"[(id: "c", name: "C", hit_die: 8)]"#)?;
        let races = RaceDatabase::from_ron(r#"[(id: "r", name: "R")]"#)?;
        let key = ContentId::new("c")?;
        let class = classes.get(&key).ok_or("class")?;
        let race = races.get(&ContentId::new("r")?).ok_or("race")?;
        let inn = ContentId::new("inn")?;
        let at_inn = CharacterLocation::AtInn(inn.clone());
        let mut roster = Roster::default();
        let mut ids = Vec::new();
        for n in 0..7 {
            let id = ContentId::new(format!("m{n}"))?;
            let sheet = CharacterSheet::create(id.clone(), "M", class, race, Stats::default());
            let place = if n < 6 {
                CharacterLocation::InParty
            } else {
                at_inn.clone()
            };
            roster.add(sheet, place)?;
            ids.push(id);
        }
        assert_eq!(
            roster.recruit(&ids[6], &at_inn),
            Err(RosterError::PartyFull)
        );
        roster.swap(&ids[0], &ids[6], &inn)?;
        assert_eq!(
            roster.recruit(&ids[0], &at_inn),
            Err(RosterError::PartyFull)
        );
        for id in &ids[1..6] {
            roster.dismiss(id, inn.clone())?;
        }
        assert_eq!(
            roster.dismiss(&ids[6], inn.clone()),
            Err(RosterError::PartyEmpty)
        );
        Ok(())
    }
}
