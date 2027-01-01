// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Recruiting companions through dialogue and lodging them at inns.
//!
//! Travelling, lodged, and stronghold characters share one roster of at most
//! [`MAX_ROSTER_SIZE`].

use crate::Simulation;
use acrux_domain::party::{Character, Party, PartyDefinition};
use acrux_domain::roster::MAX_ROSTER_SIZE;
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::GameEvent;
use acrux_protocol::economy::EconomyEvent;
use acrux_protocol::snapshot::Lodger;

impl Simulation {
    /// Characters waiting at inns.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// assert!(Simulation::new(1).lodgers().is_empty());
    /// ```
    #[must_use]
    pub fn lodgers(&self) -> &[Lodger] {
        &self.lodgers
    }

    /// Brings `id` into the party, from an inn, the keep, or the recruit list.
    pub(crate) fn recruit(
        &mut self,
        id: &ContentId,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let lodged = self.lodgers.iter().position(|l| &l.member.id == id);
        let (member, starting_gold, starting_gems) = match lodged {
            Some(index) => (self.lodgers[index].member.clone(), 0, 0),
            None => match self.stronghold.benched(id) {
                Some(member) => (member.clone(), 0, 0),
                None => self.new_recruit(id)?,
            },
        };
        self.add_traveller(member, events)?;
        if let Some(party) = self.party.as_mut() {
            party.gold = party.gold.saturating_add(u64::from(starting_gold));
            party.gems = party.gems.saturating_add(starting_gems);
        }
        if let Some(index) = lodged {
            self.lodgers.remove(index);
        }
        self.stronghold.bench.retain(|c| &c.id != id);
        Ok(())
    }

    /// Sends a new recruit to wait at an innkeeper's.
    pub(crate) fn send_to_inn(
        &mut self,
        id: &ContentId,
        innkeeper: &ContentId,
    ) -> Result<(), String> {
        if self.lodgers.iter().any(|l| &l.member.id == id) || self.stronghold.benched(id).is_some()
        {
            return Err(format!("'{id}' is already waiting"));
        }
        let (member, _, _) = self.new_recruit(id)?;
        self.lodgers.push(Lodger {
            innkeeper_id: innkeeper.clone(),
            member,
        });
        Ok(())
    }

    /// Takes a character waiting at `innkeeper`'s into the party.
    pub(crate) fn join_from_inn(
        &mut self,
        innkeeper: &ContentId,
        id: &ContentId,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        if !self
            .lodgers
            .iter()
            .any(|l| &l.innkeeper_id == innkeeper && &l.member.id == id)
        {
            return Err(format!("'{id}' is not waiting here"));
        }
        self.recruit(id, events)
    }

    /// Leaves a party member at `innkeeper`'s. The last member cannot stay.
    pub(crate) fn leave_at_inn(
        &mut self,
        innkeeper: &ContentId,
        uid: EntityUid,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let party = self.party.as_mut().ok_or("there is no party")?;
        let member = party.remove_member(uid).map_err(|e| e.to_string())?;
        self.orders.remove(&uid);
        events.push(GameEvent::Economy(EconomyEvent::RosterChanged {
            name: member.name.clone(),
            joined: false,
        }));
        self.lodgers.push(Lodger {
            innkeeper_id: innkeeper.clone(),
            member,
        });
        Ok(())
    }

    /// Builds a character from the campaign recruit list, returning the
    /// spawned character and its one-time starting gold and gems.
    fn new_recruit(&self, id: &ContentId) -> Result<(Character, u32, u32), String> {
        let party = self.party.as_ref().ok_or("there is no party")?;
        if party.members().iter().any(|m| &m.id == id) {
            return Err(format!("'{id}' is already in the party"));
        }
        let enrolled = party.members().len() + self.lodgers.len() + self.stronghold.bench.len();
        if enrolled >= MAX_ROSTER_SIZE {
            return Err("the roster is full".to_string());
        }
        let def = self
            .recruits
            .iter()
            .find(|m| &m.id == id)
            .ok_or_else(|| format!("'{id}' cannot be recruited"))?;
        let alone = PartyDefinition {
            members: vec![def.clone()],
            recruits: Vec::new(),
        };
        let mut built =
            Party::spawn(&alone, party.lead().position, 0.0).map_err(|e| e.to_string())?;
        built
            .attach_sheets(&alone, &self.rules)
            .map_err(|e| e.to_string())?;
        Ok((built.lead().clone(), def.starting_gold, def.starting_gems))
    }

    fn add_traveller(
        &mut self,
        mut member: Character,
        events: &mut Vec<GameEvent>,
    ) -> Result<(), String> {
        let party = self.party.as_mut().ok_or("there is no party")?;
        member.position = party.lead().position;
        let name = member.name.clone();
        party.add_member(member).map_err(|e| e.to_string())?;
        events.push(GameEvent::Economy(EconomyEvent::RosterChanged {
            name,
            joined: true,
        }));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FlatGround;
    use acrux_domain::types::WorldPos;

    #[test]
    fn test_recruiting_with_inn_and_party_limits_moves_characters()
    -> Result<(), Box<dyn std::error::Error>> {
        let data =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let party = PartyDefinition::load_from_file(&data.join("characters.ron"))?;
        let mut sim = Simulation::new(1);
        sim.set_rules(acrux_domain::rules::RulesContent::load_from_dir(&data)?);
        sim.spawn_party(&party, WorldPos::ZERO, 0.0, &FlatGround)?;
        let (recruit, inn) = (ContentId::new("dagna")?, ContentId::new("innkeeper_mara")?);
        let mut events = Vec::new();

        assert!(sim.recruit(&recruit, &mut events).is_err(), "party of six");
        sim.send_to_inn(&recruit, &inn)?;
        let leaving = sim.party().ok_or("no party")?.members()[5].uid;
        sim.leave_at_inn(&inn, leaving, &mut events)?;
        sim.join_from_inn(&inn, &recruit, &mut events)?;

        let travelling = sim.party().ok_or("no party")?;
        assert!(travelling.members().iter().any(|m| m.id == recruit));
        assert_eq!(sim.lodgers().len(), 1);
        Ok(())
    }
}
