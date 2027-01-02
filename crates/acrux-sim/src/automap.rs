// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Authoritative fog-of-war tracking and player map-pin management.

use crate::Simulation;
use crate::simulation::rejected;
use acrux_domain::automap::AutomapMemory;
use acrux_domain::config::AutomapConfig;
use acrux_domain::types::ContentId;
use acrux_protocol::GameEvent;
use acrux_protocol::automap::{AutomapCommand, AutomapEvent};
use std::collections::{BTreeMap, BTreeSet};

const MIN_REVEAL_STEP_M: f32 = 0.5;

impl Simulation {
    /// Returns the persistent automap fog-of-war memory and pins.
    #[must_use]
    pub const fn automap(&self) -> &AutomapMemory {
        &self.automap
    }

    /// Returns the active campaign automap configuration.
    #[must_use]
    pub const fn automap_config(&self) -> &AutomapConfig {
        &self.automap_config
    }

    /// Updates the campaign automap fog-of-war configuration.
    pub fn set_automap_config(&mut self, config: AutomapConfig) {
        self.automap_config = config;
    }

    /// Registers solid dungeon wall cells `(floor_level, gx, gz)` for line-of-sight occlusion.
    pub fn set_area_wall_cells(&mut self, cells: BTreeSet<(i32, i32, i32)>) {
        self.area_wall_cells = cells;
    }

    /// Computes the discrete floor level for a world Y elevation in the current area.
    #[must_use]
    pub fn floor_for_y(&self, y: f32) -> i32 {
        if self.area_is_indoor {
            ((y + 1.0) / self.area_level_height_m.max(0.1)).floor() as i32
        } else {
            0
        }
    }

    pub(crate) fn handle_automap(&mut self, command: AutomapCommand, events: &mut Vec<GameEvent>) {
        match command {
            AutomapCommand::AddPin {
                area_id,
                floor_level,
                position,
                label,
                note,
                icon,
            } => {
                match self
                    .automap
                    .add_pin(area_id, floor_level, position, &label, &note, icon)
                {
                    Ok(pin) => events.push(GameEvent::Automap(AutomapEvent::PinAdded { pin })),
                    Err(err) => events.push(rejected(&err.to_string())),
                }
            }
            AutomapCommand::EditPin {
                id,
                label,
                note,
                icon,
            } => match self.automap.edit_pin(id, &label, &note, icon) {
                Ok(pin) => events.push(GameEvent::Automap(AutomapEvent::PinUpdated { pin })),
                Err(err) => events.push(rejected(&err.to_string())),
            },
            AutomapCommand::RemovePin { id } => match self.automap.remove_pin(id) {
                Ok(()) => events.push(GameEvent::Automap(AutomapEvent::PinRemoved { id })),
                Err(err) => events.push(rejected(&err.to_string())),
            },
            AutomapCommand::RevealRegion {
                area_id,
                floor_level,
                center,
                radius_m,
            } => {
                self.reveal_area_map(&area_id, floor_level, center, radius_m, events);
            }
        }
    }

    pub(crate) fn reveal_area_map(
        &mut self,
        area_id: &ContentId,
        floor_level: i32,
        center: [f32; 2],
        radius_m: f32,
        events: &mut Vec<GameEvent>,
    ) {
        let is_current_indoor =
            self.area_is_indoor && self.economy.area_id.as_ref() == Some(area_id);
        let wall_cells = &self.area_wall_cells;
        let count = self.automap.reveal_disc(
            area_id,
            floor_level,
            center[0],
            center[1],
            radius_m,
            |gx, gz| is_current_indoor && wall_cells.contains(&(floor_level, gx, gz)),
        );
        if count > 0 {
            events.push(GameEvent::Automap(AutomapEvent::CellsRevealed {
                area_id: area_id.clone(),
                floor_level,
                count,
            }));
        }
    }

    pub(crate) fn reveal_around_party(&mut self, events: &mut Vec<GameEvent>) {
        if !self.automap_config.fog_of_war_enabled {
            return;
        }
        let Some(area_id) = self.economy.area_id.clone() else {
            return;
        };
        let Some(party) = &self.party else {
            return;
        };

        let radius = if self.area_is_indoor {
            self.automap_config.indoor_reveal_radius_m
        } else {
            self.automap_config.outdoor_reveal_radius_m
        };
        let is_indoor = self.area_is_indoor;
        let level_height = self.area_level_height_m.max(0.1);

        let mut to_reveal = Vec::new();
        for member in party.members().iter().filter(|m| m.hp > 0) {
            let floor = if is_indoor {
                ((member.position.y() + 1.0) / level_height).floor() as i32
            } else {
                0
            };
            let pos = [member.position.x(), member.position.z()];
            let moved = match self.last_reveal_positions.get(&member.uid) {
                Some(&(prev_floor, prev_pos)) => {
                    prev_floor != floor
                        || (pos[0] - prev_pos[0]).hypot(pos[1] - prev_pos[1]) >= MIN_REVEAL_STEP_M
                }
                None => true,
            };
            if moved {
                self.last_reveal_positions.insert(member.uid, (floor, pos));
                to_reveal.push((floor, pos));
            }
        }

        if to_reveal.is_empty() {
            return;
        }

        let mut revealed_by_floor: BTreeMap<i32, usize> = BTreeMap::new();
        let wall_cells = &self.area_wall_cells;
        for (floor, [cx, cz]) in to_reveal {
            let count = self
                .automap
                .reveal_disc(&area_id, floor, cx, cz, radius, |gx, gz| {
                    is_indoor && wall_cells.contains(&(floor, gx, gz))
                });
            if count > 0 {
                *revealed_by_floor.entry(floor).or_insert(0) += count;
            }
        }

        for (floor_level, count) in revealed_by_floor {
            events.push(GameEvent::Automap(AutomapEvent::CellsRevealed {
                area_id: area_id.clone(),
                floor_level,
                count,
            }));
        }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::FlatGround;
    use acrux_domain::automap::MapPinIcon;
    use acrux_domain::party::PartyDefinition;
    use acrux_domain::rules::RulesContent;
    use acrux_domain::types::WorldPos;
    use acrux_protocol::GameCommand;
    use acrux_protocol::journal::JournalCommand;
    use std::path::Path;

    fn test_sim() -> Simulation {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let rules = RulesContent::load_from_dir(&data).expect("rules");
        let def = PartyDefinition::load_from_file(&data.join("characters.ron")).expect("party");
        let mut sim = Simulation::new(13);
        sim.set_rules(rules);
        sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
            .expect("spawn");
        sim
    }

    #[test]
    fn test_simulation_automap_reveals_along_party_path_and_occludes_behind_walls() {
        let mut sim = Simulation::new(13);
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let rules = RulesContent::load_from_dir(&data).expect("rules");
        let def = PartyDefinition::load_from_file(&data.join("characters.ron")).expect("party");
        sim.set_rules(rules);
        let crypt = ContentId::new("dungeon_crypt").expect("id");
        sim.step(GameCommand::LoadArea {
            area_id: crypt.clone(),
        });
        sim.set_area_metadata(crypt.clone(), "Crypt".to_string(), true, 4.0);
        // Wall at gx = 2 on floor 0
        let mut walls = BTreeSet::new();
        for gz in -10..=10 {
            walls.insert((0, 2, gz));
        }
        sim.set_area_wall_cells(walls);
        sim.spawn_party(&def, WorldPos::from_xyz(1.0, 0.0, 1.0), 0.0, &FlatGround)
            .expect("spawn");

        assert!(sim.automap().is_explored(&crypt, 0, 1.0, 1.0));
        // Behind gx = 2 (x = 7.0 -> gx = 3) must remain occluded
        assert!(!sim.automap().is_explored(&crypt, 0, 7.0, 1.0));
        // Farther south (z = 24.0) is outside initial 14 m indoor reveal radius.
        assert!(!sim.automap().is_explored(&crypt, 0, 1.0, 24.0));

        // Walk south along the open corridor to verify movement-triggered reveal.
        sim.step(GameCommand::MovePartyTo {
            target: WorldPos::from_xyz(1.0, 0.0, 16.0),
        });
        for _ in 0..40 {
            sim.step(GameCommand::Advance { delta_secs: 0.25 });
        }
        assert!(sim.automap().is_explored(&crypt, 0, 1.0, 24.0));
        // Still occluded behind the wall at gx = 2.
        assert!(!sim.automap().is_explored(&crypt, 0, 7.0, 1.0));
    }

    #[test]
    fn test_save_and_restore_preserves_journal_entries_pins_and_explored_cells() {
        let mut sim = test_sim();
        let meadow = ContentId::new("outdoor_meadow").expect("id");
        sim.step(GameCommand::LoadArea {
            area_id: meadow.clone(),
        });
        sim.step(GameCommand::Journal(JournalCommand::AddNote {
            title: "Campfire".to_string(),
            body: "Safe spot to rest.".to_string(),
            area_id: Some(meadow.clone()),
        }));
        sim.step(GameCommand::Automap(AutomapCommand::AddPin {
            area_id: meadow.clone(),
            floor_level: 0,
            position: [5.0, 5.0],
            label: "Shrine".to_string(),
            note: "Ancient stone.".to_string(),
            icon: MapPinIcon::Quest,
        }));

        let snapshot = sim.snapshot();
        let encoded = ron::to_string(&snapshot).expect("serialize snapshot to RON");
        let decoded: acrux_protocol::snapshot::GameSnapshot =
            ron::from_str(&encoded).expect("deserialize snapshot from RON");
        let mut restored = Simulation::new(99);
        restored.restore(decoded).expect("restore");

        assert!(
            restored
                .journal()
                .entries
                .iter()
                .any(|e| e.title == "Campfire")
        );
        assert_eq!(restored.automap().pins.len(), 1);
        assert_eq!(restored.automap().pins[0].label, "Shrine");
        assert!(restored.automap().is_explored(&meadow, 0, 0.0, 0.0));
    }
}
