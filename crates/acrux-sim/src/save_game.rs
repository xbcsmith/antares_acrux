// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Versioned RON save files and the simulation's snapshot and restore.

use crate::simulation::Simulation;
use acrux_domain::path_security::{PathSecurityError, validate_identifier};
use acrux_domain::timestamp::utc_now_rfc3339;
use acrux_protocol::GameEvent;
use acrux_protocol::save::{SaveCommand, SaveEvent, SaveSlotInfo};
use acrux_protocol::snapshot::{GameSnapshot, RngState, SAVE_VERSION};
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Why a save operation failed.
#[derive(Error, Debug)]
pub enum SaveError {
    /// The slot name is unsafe as a file name.
    #[error("Invalid save slot name: {0}")]
    InvalidSlot(#[from] PathSecurityError),
    /// The slot does not exist.
    #[error("Save slot '{0}' does not exist")]
    NotFound(String),
    /// The file was written by an incompatible version.
    #[error("Save version {found} is not supported (expected {expected})")]
    VersionMismatch {
        /// Version in the file.
        found: u32,
        /// Version this build reads.
        expected: u32,
    },
    /// Reading or writing failed.
    #[error("Save I/O failed for '{path}': {source}")]
    Io {
        /// File involved.
        path: String,
        /// Underlying error.
        source: std::io::Error,
    },
    /// The file is not a valid save.
    #[error("Save data is invalid: {0}")]
    Parse(String),
}

#[derive(Deserialize)]
struct VersionProbe {
    version: u32,
}

/// Reads and writes save slots in one directory.
///
/// # Examples
///
/// ```
/// use acrux_sim::{SaveGameManager, Simulation};
///
/// let dir = std::env::temp_dir().join("acrux_doc_saves");
/// let manager = SaveGameManager::new(&dir);
/// let sim = Simulation::new(7);
/// manager.save("quick", &sim.snapshot()).expect("saves");
/// let loaded = manager.load("quick").expect("loads");
/// assert_eq!(loaded.time, sim.time);
/// assert!(manager.load("../escape").is_err());
/// # manager.delete("quick").expect("cleans up");
/// ```
#[derive(Debug, Clone)]
pub struct SaveGameManager {
    dir: PathBuf,
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> SaveError + '_ {
    |source| SaveError::Io {
        path: path.display().to_string(),
        source,
    }
}

impl SaveGameManager {
    /// Manages saves in `dir`, which is created on the first save.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn slot_path(&self, slot: &str) -> Result<PathBuf, SaveError> {
        validate_identifier(slot)?;
        Ok(self.dir.join(format!("{slot}.ron")))
    }

    /// Writes `snapshot` to `slot` through a temporary file, so a crash never
    /// leaves a half-written save.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError`] for a bad slot name, serialization, or I/O failure.
    pub fn save(&self, slot: &str, snapshot: &GameSnapshot) -> Result<SaveSlotInfo, SaveError> {
        let path = self.slot_path(slot)?;
        std::fs::create_dir_all(&self.dir).map_err(io_err(&self.dir))?;
        let text = ron::ser::to_string_pretty(snapshot, ron::ser::PrettyConfig::default())
            .map_err(|e| SaveError::Parse(e.to_string()))?;
        let temp = self.dir.join(format!("{slot}.ron.tmp"));
        std::fs::write(&temp, text).map_err(io_err(&temp))?;
        std::fs::rename(&temp, &path).map_err(io_err(&path))?;
        Ok(info_of(slot, snapshot))
    }

    /// Reads `slot`.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::NotFound`], [`SaveError::VersionMismatch`], or
    /// another [`SaveError`] when the file cannot be read.
    pub fn load(&self, slot: &str) -> Result<GameSnapshot, SaveError> {
        let path = self.slot_path(slot)?;
        let text = std::fs::read_to_string(&path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                SaveError::NotFound(slot.to_string())
            } else {
                io_err(&path)(source)
            }
        })?;
        let probe: VersionProbe =
            ron::from_str(&text).map_err(|e| SaveError::Parse(e.to_string()))?;
        if probe.version != SAVE_VERSION {
            return Err(SaveError::VersionMismatch {
                found: probe.version,
                expected: SAVE_VERSION,
            });
        }
        ron::from_str(&text).map_err(|e| SaveError::Parse(e.to_string()))
    }

    /// Lists readable slots, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::Io`] when the directory exists but cannot be read.
    pub fn list(&self) -> Result<Vec<SaveSlotInfo>, SaveError> {
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_err(&self.dir)(e)),
        };
        let mut slots = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("ron") {
                continue;
            }
            let Some(slot) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            // Unreadable or foreign-version files are left out of the menu.
            if let Ok(snapshot) = self.load(slot) {
                slots.push(info_of(slot, &snapshot));
            }
        }
        slots.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(a.slot.cmp(&b.slot)));
        Ok(slots)
    }

    /// Deletes `slot`.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::NotFound`] when it does not exist.
    pub fn delete(&self, slot: &str) -> Result<(), SaveError> {
        let path = self.slot_path(slot)?;
        std::fs::remove_file(&path).map_err(|source| {
            if source.kind() == std::io::ErrorKind::NotFound {
                SaveError::NotFound(slot.to_string())
            } else {
                io_err(&path)(source)
            }
        })
    }
}

fn info_of(slot: &str, snapshot: &GameSnapshot) -> SaveSlotInfo {
    SaveSlotInfo {
        slot: slot.to_string(),
        saved_at: snapshot.saved_at.clone(),
        area_id: snapshot.area_id.clone(),
        day: snapshot.time.day,
        party_size: snapshot.party.as_ref().map_or(0, |p| p.members().len()),
        version: snapshot.version,
    }
}

impl Simulation {
    /// Where save slots are kept.
    pub fn set_save_dir(&mut self, dir: impl Into<PathBuf>) {
        self.economy.save_dir = Some(dir.into());
    }

    /// Stores the serialized state of an open combat encounter so the next
    /// snapshot carries it; pass `None` when exploring.
    pub fn set_combat_save(&mut self, combat: Option<String>) {
        self.economy.combat_save = combat;
    }

    /// The combat state restored by the last load, for the combat module to
    /// take up. It stays until replaced.
    #[must_use]
    pub fn combat_save(&self) -> Option<&str> {
        self.economy.combat_save.as_deref()
    }

    /// Captures everything needed to resume this game.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// let sim = Simulation::new(3);
    /// let snapshot = sim.snapshot();
    /// assert_eq!(snapshot.version, acrux_protocol::snapshot::SAVE_VERSION);
    /// ```
    #[must_use]
    pub fn snapshot(&self) -> GameSnapshot {
        GameSnapshot {
            version: SAVE_VERSION,
            saved_at: utc_now_rfc3339(),
            area_id: self.economy.area_id.clone(),
            time: self.time,
            rng: RngState {
                seed: self.rng.get_seed(),
                word_pos: {
                    let pos = self.rng.get_word_pos();
                    [(pos >> 64) as u64, pos as u64]
                },
            },
            party: self.party.clone(),
            formation: self.formation,
            follow_mode: self.follow_mode,
            merchants: self.economy.merchants.clone(),
            // Area containers are saved by authored key, not by uid.
            containers: self
                .economy
                .containers
                .iter()
                .filter(|(uid, _)| !self.economy.container_keys.contains_key(uid))
                .map(|(uid, contents)| (*uid, contents.clone()))
                .collect(),
            stored_containers: self.economy.stored_containers.clone(),
            defeated: self.saved_defeated(),
            doors: self.saved_doors(),
            active_spells: self.economy.active_spells.clone(),
            quest_log: self.economy.quest_log.clone(),
            flags: self.economy.flags.clone(),
            reputation: self.economy.reputation.clone(),
            combat: self.economy.combat_save.clone(),
            companions: self.economy.companions.clone(),
            stronghold: self.stronghold.clone(),
            lodgers: self.lodgers.clone(),
            key_map: self.key_overrides.clone(),
            bodies: self.saved_bodies(),
            journal: self.journal.clone(),
            automap: self.automap.clone(),
        }
    }

    /// Replaces the game state with `snapshot`. Area contents (interactables,
    /// actors) are not part of a save; the host reloads the area afterwards.
    ///
    /// # Errors
    ///
    /// Returns [`SaveError::VersionMismatch`] for a snapshot of another version.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_sim::Simulation;
    ///
    /// let mut sim = Simulation::new(3);
    /// let mut snapshot = sim.snapshot();
    /// snapshot.version += 1;
    /// assert!(sim.restore(snapshot).is_err());
    /// ```
    pub fn restore(&mut self, snapshot: GameSnapshot) -> Result<(), SaveError> {
        if snapshot.version != SAVE_VERSION {
            return Err(SaveError::VersionMismatch {
                found: snapshot.version,
                expected: SAVE_VERSION,
            });
        }
        let mut rng = ChaCha8Rng::from_seed(snapshot.rng.seed);
        rng.set_word_pos(
            (u128::from(snapshot.rng.word_pos[0]) << 64) | u128::from(snapshot.rng.word_pos[1]),
        );
        self.rng = rng;
        self.time = snapshot.time;
        self.party = snapshot.party;
        self.formation = snapshot.formation;
        self.follow_mode = snapshot.follow_mode;
        self.economy.area_id = snapshot.area_id;
        self.economy.merchants = snapshot.merchants;
        self.economy.containers = snapshot.containers;
        self.economy.container_keys.clear();
        self.economy.stored_containers = snapshot.stored_containers;
        self.restore_area_memory(snapshot.defeated, snapshot.doors, snapshot.bodies);
        self.economy.active_spells = snapshot.active_spells;
        self.economy.quest_log = snapshot.quest_log;
        self.economy.flags = snapshot.flags;
        self.economy.reputation = snapshot.reputation;
        self.economy.combat_save = snapshot.combat;
        self.economy.companions = snapshot.companions;
        self.economy.banter_clock = 0.0;
        self.stronghold = snapshot.stronghold;
        self.lodgers = snapshot.lodgers;
        self.key_overrides = snapshot.key_map;
        self.journal = snapshot.journal;
        self.automap = snapshot.automap;
        self.last_reveal_positions.clear();
        self.siege_attackers.clear();
        self.found_stronghold();
        self.steer = [0.0; 2];
        self.reset_orders();
        Ok(())
    }

    pub(crate) fn handle_save(&mut self, command: SaveCommand, events: &mut Vec<GameEvent>) {
        let event = self.run_save(command);
        events.push(GameEvent::Save(event));
    }

    fn run_save(&mut self, command: SaveCommand) -> SaveEvent {
        let slot_of = |c: &SaveCommand| match c {
            SaveCommand::Save { slot }
            | SaveCommand::Load { slot }
            | SaveCommand::Delete { slot } => Some(slot.clone()),
            SaveCommand::ListSlots => None,
        };
        let slot = slot_of(&command);
        let Some(dir) = self.economy.save_dir.clone() else {
            return SaveEvent::Failed {
                slot,
                reason: "no save directory is configured".to_string(),
            };
        };
        let mutates = matches!(command, SaveCommand::Save { .. } | SaveCommand::Load { .. });
        if mutates && self.dialogue_active() {
            return SaveEvent::Failed {
                slot,
                reason: "cannot save or load during a conversation".to_string(),
            };
        }
        if mutates && self.combat_active() {
            // The tactical encounter is not part of a snapshot, so a save would
            // lose it and a load would leave a stale one running.
            return SaveEvent::Failed {
                slot,
                reason: "cannot save or load during combat".to_string(),
            };
        }
        let manager = SaveGameManager::new(dir);
        let result = match command {
            SaveCommand::Save { slot } => manager
                .save(&slot, &self.snapshot())
                .map(|info| SaveEvent::Saved { info }),
            SaveCommand::Load { slot } => manager.load(&slot).and_then(|snapshot| {
                let area_id = snapshot.area_id.clone();
                self.restore(snapshot)?;
                Ok(SaveEvent::Loaded { slot, area_id })
            }),
            SaveCommand::ListSlots => manager.list().map(|slots| SaveEvent::Slots { slots }),
            SaveCommand::Delete { slot } => {
                manager.delete(&slot).map(|()| SaveEvent::Deleted { slot })
            }
        };
        result.unwrap_or_else(|e| SaveEvent::Failed {
            slot,
            reason: e.to_string(),
        })
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Test setup failures should panic loudly.
mod tests {
    use super::*;
    use crate::economy_test_support::sim_with_party;
    use rand::RngExt;

    #[test]
    fn test_save_and_load_round_trip_restores_state_and_rng_stream() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (mut sim, _) = sim_with_party(77);
        sim.flags_mut().set("met_elder", true);
        sim.step(acrux_protocol::GameCommand::LoadArea {
            area_id: acrux_domain::types::ContentId::new("meadow").expect("slug"),
        });
        // Consume some randomness so the stream position is non-trivial.
        let _warmup: u64 = sim.rng.random_range(0..u64::MAX);
        let manager = SaveGameManager::new(dir.path());
        manager.save("quick", &sim.snapshot()).expect("saves");

        let mut restored = Simulation::new(1);
        restored
            .restore(manager.load("quick").expect("loads"))
            .expect("restores");
        assert_eq!(restored.party().map(|p| p.gold), Some(77));
        assert!(restored.flags().get("met_elder"));
        assert_eq!(restored.current_area().map(|a| a.as_str()), Some("meadow"));
        let original: Vec<u64> = (0..4).map(|_| sim.rng.random_range(0..u64::MAX)).collect();
        let resumed: Vec<u64> = (0..4)
            .map(|_| restored.rng.random_range(0..u64::MAX))
            .collect();
        assert_eq!(original, resumed);
        assert_eq!(manager.list().expect("lists").len(), 1);
    }

    #[test]
    fn test_manager_rejects_bad_slots_versions_and_missing_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let manager = SaveGameManager::new(dir.path());
        let sim = Simulation::new(1);
        for slot in ["../evil", "a/b", "", "with space"] {
            assert!(
                matches!(
                    manager.save(slot, &sim.snapshot()),
                    Err(SaveError::InvalidSlot(_))
                ),
                "slot {slot:?}"
            );
        }
        assert!(matches!(
            manager.load("nothing"),
            Err(SaveError::NotFound(_))
        ));

        let mut old = sim.snapshot();
        old.version = SAVE_VERSION + 1;
        manager.save("future", &old).expect("writes");
        assert!(matches!(
            manager.load("future"),
            Err(SaveError::VersionMismatch { .. })
        ));
        assert!(
            manager.list().expect("lists").is_empty(),
            "foreign versions are hidden"
        );
    }
}
