// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Characters (`data/characters.ron`) and the runtime party with its Lead Character.
//!
//! This is the subset of the Phase 0 character model that spatial play needs.
//! Attributes, classes, and inventory are added by the later domain port.

use crate::character::{CharacterLore, CharacterSheet, Sex};
use crate::conditions::ActiveCondition;
use crate::inventory::{EquipSlot, InventorySlot};
use crate::items::{Alignment, ItemDatabase, slot_for};
use crate::path_security::validate_campaign_relative_path;
use crate::rules::RulesContent;
use crate::stats::Stats;
use crate::types::{ContentId, EntityUid, WorldPos};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use thiserror::Error;

/// Maximum number of active party members.
pub const MAX_PARTY_SIZE: usize = 6;

fn default_hit_points() -> u32 {
    20
}

fn default_portrait_color() -> [f32; 3] {
    [0.45, 0.5, 0.6]
}

/// Authored definition of one starting party member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartyMemberDef {
    /// Unique identifier within the party.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Rigged `.glb` model identifier in `models.ron`.
    pub model_id: ContentId,
    /// Maximum hit points.
    #[serde(default = "default_hit_points")]
    pub max_hp: u32,
    /// Portrait strip tint `[r, g, b]` in `[0.0, 1.0]`.
    #[serde(default = "default_portrait_color")]
    pub portrait_color: [f32; 3],
    /// Equipped model IDs keyed by socket (`hand_r`, `hand_l`, `head`, ...).
    #[serde(default)]
    pub equipment: BTreeMap<String, ContentId>,
    /// Bonus added to the d20 stealth roll against enemy perception.
    #[serde(default)]
    pub stealth_modifier: i32,
    /// Class in `classes.ron`; with `race_id` it gives the member an RPG sheet.
    #[serde(default)]
    pub class_id: Option<ContentId>,
    /// Race in `races.ron`.
    #[serde(default)]
    pub race_id: Option<ContentId>,
    /// Starting attributes; defaults to all tens.
    #[serde(default)]
    pub stats: Option<Stats>,
    /// Items placed in the backpack in addition to the class kit.
    #[serde(default)]
    pub starting_items: Vec<ContentId>,
    /// Spells in `spells.ron` the member knows at the start.
    #[serde(default)]
    pub known_spells: Vec<ContentId>,
    /// In `characters.ron`: whether the character starts in the party. The
    /// ones that do not can be recruited in the world.
    #[serde(default)]
    pub in_party: bool,
    /// Character sex.
    #[serde(default)]
    pub sex: Sex,
    /// Moral alignment.
    #[serde(default)]
    pub alignment: Alignment,
    /// Explicit campaign-relative HUD portrait image path (e.g. `"assets/portraits/roland.png"`).
    #[serde(default)]
    pub portrait_path: Option<String>,
    /// Compact one-line character description.
    #[serde(default)]
    pub description: String,
    /// Explicit campaign-relative external lore RON file path (e.g. `"data/lore/roland.ron"`).
    #[serde(default)]
    pub lore_file: Option<String>,
    /// Resolved character lore loaded from `lore_file` at campaign load time.
    #[serde(skip)]
    pub lore: Option<CharacterLore>,
    /// Gold this character brings to the party purse on game start or initial recruitment.
    #[serde(default)]
    pub starting_gold: u32,
    /// Gems this character brings to the party purse on game start or initial recruitment.
    #[serde(default)]
    pub starting_gems: u32,
}

/// Every character of a campaign as `data/characters.ron` stores them: one
/// list, where `in_party` marks the starting party.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CharactersFile {
    /// Every character. Those with `in_party` set, in order, are the starting
    /// party and the first is the initial Lead Character.
    pub characters: Vec<PartyMemberDef>,
}

impl CharactersFile {
    /// Splits the list into the starting party and the recruits.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::party::CharactersFile;
    ///
    /// let file: CharactersFile = ron::from_str(r#"(characters: [
    ///     (id: "a", name: "Ada", model_id: "hero", in_party: true),
    ///     (id: "b", name: "Bo", model_id: "hero"),
    /// ])"#).expect("valid RON");
    /// let party = file.into_definition();
    /// assert_eq!(party.members.len(), 1);
    /// assert_eq!(party.recruits[0].name, "Bo");
    /// ```
    #[must_use]
    pub fn into_definition(self) -> PartyDefinition {
        let (members, recruits) = self
            .characters
            .into_iter()
            .partition(|character| character.in_party);
        PartyDefinition { members, recruits }
    }

    /// Joins a party definition into one list, starting party first.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::party::{CharactersFile, PartyDefinition};
    ///
    /// let party: PartyDefinition = ron::from_str(r#"(
    ///     members: [(id: "a", name: "Ada", model_id: "hero")],
    ///     recruits: [(id: "b", name: "Bo", model_id: "hero")],
    /// )"#).expect("valid RON");
    /// let file = CharactersFile::from_definition(party);
    /// let flags: Vec<bool> = file.characters.iter().map(|c| c.in_party).collect();
    /// assert_eq!(flags, [true, false]);
    /// ```
    #[must_use]
    pub fn from_definition(definition: PartyDefinition) -> Self {
        let flagged = |list: Vec<PartyMemberDef>, in_party| {
            list.into_iter()
                .map(move |character| PartyMemberDef {
                    in_party,
                    ..character
                })
                .collect::<Vec<_>>()
        };
        let mut characters = flagged(definition.members, true);
        characters.extend(flagged(definition.recruits, false));
        Self { characters }
    }
}

/// The party the game starts with, and the characters waiting to be recruited.
/// Built from [`CharactersFile`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartyDefinition {
    /// `1..=6` members; the first is the initial Lead Character.
    pub members: Vec<PartyMemberDef>,
    /// Companions who are not travelling yet; dialogue recruits them.
    #[serde(default)]
    pub recruits: Vec<PartyMemberDef>,
}

/// Errors produced when loading or manipulating a party.
#[derive(Error, Debug)]
pub enum PartyError {
    /// Party size was outside `1..=6`.
    #[error("A party needs 1 to {MAX_PARTY_SIZE} members, got {0}")]
    InvalidSize(usize),
    /// Two members share an identifier.
    #[error("Duplicate party member id '{0}'")]
    DuplicateMember(ContentId),
    /// The referenced runtime member is not in the party.
    #[error("Entity '{0}' is not a party member")]
    UnknownMember(EntityUid),
    /// The referenced party slot is empty.
    #[error("Party slot {0} is empty")]
    EmptySlot(usize),
    /// A member names a class that is not defined.
    #[error("Party member '{member}' uses unknown class '{class}'")]
    UnknownClass {
        /// Member id.
        member: ContentId,
        /// Missing class id.
        class: ContentId,
    },
    /// A member names a race that is not defined.
    #[error("Party member '{member}' uses unknown race '{race}'")]
    UnknownRace {
        /// Member id.
        member: ContentId,
        /// Missing race id.
        race: ContentId,
    },
    /// Failed to write the characters file.
    #[error("Failed to write characters file '{path}': {message}")]
    Write {
        /// File path.
        path: String,
        /// What went wrong.
        message: String,
    },
    /// Failed to read the party file.
    #[error("Failed to read party file '{path}': {source}")]
    Io {
        /// File path.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse the party file.
    #[error("Failed to parse party RON: {0}")]
    Parse(#[from] ron::error::SpannedError),
    /// Failed to validate or load a member's external lore file.
    #[error("Failed to load lore '{path}' for character '{member}': {reason}")]
    Lore {
        /// Member id.
        member: ContentId,
        /// Configured lore file path.
        path: String,
        /// Failure reason.
        reason: String,
    },
}

impl PartyDefinition {
    /// Checks the party size and member ID uniqueness.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::InvalidSize`] or [`PartyError::DuplicateMember`].
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::party::{PartyDefinition, PartyError};
    ///
    /// let empty = PartyDefinition { members: Vec::new(), recruits: Vec::new() };
    /// assert!(matches!(empty.validate(), Err(PartyError::InvalidSize(0))));
    /// ```
    pub fn validate(&self) -> Result<(), PartyError> {
        if self.members.is_empty() || self.members.len() > MAX_PARTY_SIZE {
            return Err(PartyError::InvalidSize(self.members.len()));
        }
        let mut seen = BTreeSet::new();
        for member in self.members.iter().chain(&self.recruits) {
            if !seen.insert(&member.id) {
                return Err(PartyError::DuplicateMember(member.id.clone()));
            }
        }
        Ok(())
    }

    /// Loads and validates a [`PartyDefinition`] from a RON file.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError`] on I/O, parse, or validation failure.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::party::{PartyDefinition, PartyError};
    ///
    /// let missing = std::env::temp_dir().join("acrux_no_such_dir/characters.ron");
    /// let result = PartyDefinition::load_from_file(&missing);
    /// assert!(matches!(result, Err(PartyError::Io { .. })));
    /// ```
    pub fn load_from_file(path: &Path) -> Result<Self, PartyError> {
        let text = std::fs::read_to_string(path).map_err(|source| PartyError::Io {
            path: path.display().to_string(),
            source,
        })?;
        let party = Self::from_ron(&text)?;
        party.validate()?;
        Ok(party)
    }

    /// Reads `characters.ron` text. Text in the older `party.ron` form, with
    /// separate `members` and `recruits` lists, is converted.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::Parse`] when the text is in neither form. The
    /// error describes the current form.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::party::PartyDefinition;
    ///
    /// let current = r#"(characters: [(id: "a", name: "A", model_id: "m", in_party: true)])"#;
    /// let older = r#"(members: [(id: "a", name: "A", model_id: "m")])"#;
    /// for text in [current, older] {
    ///     let party = PartyDefinition::from_ron(text).expect("both forms read");
    ///     assert_eq!(party.members.len(), 1);
    ///     assert!(party.members[0].in_party);
    /// }
    /// assert!(PartyDefinition::from_ron("(oops: 1)").is_err());
    /// ```
    pub fn from_ron(text: &str) -> Result<Self, PartyError> {
        match ron::from_str::<CharactersFile>(text) {
            Ok(file) => Ok(file.into_definition()),
            Err(current) => ron::from_str::<Self>(text)
                .map(|older| CharactersFile::from_definition(older).into_definition())
                .map_err(|_| PartyError::Parse(current)),
        }
    }

    /// Resolves external [`CharacterLore`] files for every starting member and
    /// recruit that specifies `lore_file` under `campaign_root`.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::Lore`] if any `lore_file` path is unsafe, missing,
    /// or fails RON parsing.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::party::PartyDefinition;
    /// use std::path::Path;
    ///
    /// let mut def: PartyDefinition = ron::from_str(
    ///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// ).expect("valid RON");
    /// def.load_lore(Path::new(".")).expect("no lore_file to load");
    /// assert!(def.members[0].lore.is_none());
    /// ```
    pub fn load_lore(&mut self, campaign_root: &Path) -> Result<(), PartyError> {
        for member in self.members.iter_mut().chain(&mut self.recruits) {
            let Some(rel_path) = member.lore_file.as_deref() else {
                member.lore = None;
                continue;
            };
            let resolved =
                validate_campaign_relative_path(campaign_root, rel_path).map_err(|e| {
                    PartyError::Lore {
                        member: member.id.clone(),
                        path: rel_path.to_string(),
                        reason: e.to_string(),
                    }
                })?;
            let lore = CharacterLore::load_from_file(&resolved).map_err(|e| PartyError::Lore {
                member: member.id.clone(),
                path: rel_path.to_string(),
                reason: e.to_string(),
            })?;
            member.lore = Some(lore);
        }
        Ok(())
    }
}

/// Converts a campaign's `data/party.ron` into `data/characters.ron`, leaving
/// the old file as `party.ron.old`. Does nothing, and returns `false`, when
/// there is no `party.ron` or a `characters.ron` already exists.
///
/// # Errors
///
/// Returns [`PartyError`] when the old file cannot be read or understood, or
/// the new one cannot be written.
///
/// # Examples
///
/// ```
/// use acrux_domain::party::migrate_party_file;
///
/// let dir = std::env::temp_dir().join("acrux_no_such_campaign_data");
/// assert!(!migrate_party_file(&dir).expect("nothing to do"));
/// ```
pub fn migrate_party_file(data_dir: &Path) -> Result<bool, PartyError> {
    let (old, new) = (data_dir.join("party.ron"), data_dir.join("characters.ron"));
    if new.exists() || !old.is_file() {
        return Ok(false);
    }
    let party = PartyDefinition::load_from_file(&old)?;
    let text = ron::ser::to_string_pretty(
        &CharactersFile::from_definition(party),
        ron::ser::PrettyConfig::default(),
    )
    .map_err(|e| PartyError::Write {
        path: new.display().to_string(),
        message: e.to_string(),
    })?;
    let write = |from: &Path, to: &Path| {
        std::fs::write(to, &text)
            .and_then(|()| std::fs::rename(from, data_dir.join("party.ron.old")))
    };
    write(&old, &new).map_err(|e| PartyError::Write {
        path: new.display().to_string(),
        message: e.to_string(),
    })?;
    Ok(true)
}

/// One spawned party member with its own world transform.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Character {
    /// Runtime UUIDv7 identifier.
    pub uid: EntityUid,
    /// Authored identifier from `characters.ron`.
    pub id: ContentId,
    /// Display name.
    pub name: String,
    /// Model identifier in `models.ron`.
    pub model_id: ContentId,
    /// Current hit points.
    pub hp: u32,
    /// Maximum hit points.
    pub max_hp: u32,
    /// Portrait strip tint.
    pub portrait_color: [f32; 3],
    /// Equipped model IDs keyed by socket.
    pub equipment: BTreeMap<String, ContentId>,
    /// Feet position in meters.
    pub position: WorldPos,
    /// Facing yaw in radians around `+Y` (`0` faces `+Z`).
    pub yaw_rad: f32,
    /// Bonus added to the d20 stealth roll against enemy perception.
    pub stealth_modifier: i32,
    /// RPG sheet, present once rules content has been attached.
    #[serde(default)]
    pub sheet: Option<CharacterSheet>,
    /// Conditions currently affecting this member.
    #[serde(default)]
    pub conditions: Vec<ActiveCondition>,
    /// Character sex.
    #[serde(default)]
    pub sex: Sex,
    /// Explicit campaign-relative HUD portrait image path.
    #[serde(default)]
    pub portrait_path: Option<String>,
    /// Compact one-line character description.
    #[serde(default)]
    pub description: String,
    /// Resolved character lore.
    #[serde(default)]
    pub lore: Option<CharacterLore>,
}

/// The active party and which member is currently led by the player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Party {
    members: Vec<Character>,
    lead_member_uid: EntityUid,
    /// Shared party gold.
    pub gold: u64,
    /// Shared party gems, spent by the stronger spells.
    #[serde(default)]
    pub gems: u32,
}

impl Character {
    /// Sets hit points on both the character and its RPG sheet, clamped to
    /// the maximum, so the two never disagree.
    pub fn set_hp(&mut self, hp: u32) {
        self.hp = hp.min(self.max_hp);
        if let Some(sheet) = self.sheet.as_mut() {
            sheet.hp.current = u16::try_from(self.hp).unwrap_or(u16::MAX);
        }
    }

    /// Models to show on this member, keyed by socket name, with weapons drawn in hand.
    ///
    /// With a sheet, worn items decide the hands, head, waist, and armor sockets.
    /// Authored models that no item provides are cosmetic and always stay.
    #[must_use]
    pub fn visible_equipment(&self, items: &ItemDatabase) -> BTreeMap<String, ContentId> {
        self.visible_equipment_with_stance(items, true)
    }

    /// Models to show on this member, keyed by socket name, placing the equipped
    /// weapon in `"hand_r"` when `weapons_drawn` is `true` (combat) or sheathed on
    /// `"back_weapon"` when `weapons_drawn` is `false` (out of combat).
    #[must_use]
    pub fn visible_equipment_with_stance(
        &self,
        items: &ItemDatabase,
        weapons_drawn: bool,
    ) -> BTreeMap<String, ContentId> {
        let mut shown = self.equipment.clone();
        let Some(sheet) = &self.sheet else {
            if !weapons_drawn && let Some(weapon_model) = shown.remove("hand_r") {
                shown.insert("back_weapon".to_string(), weapon_model);
            }
            return shown;
        };
        shown.retain(|_, model| !items.iter().any(|i| i.model_id.as_ref() == Some(model)));
        for (slot, worn) in sheet.equipment.iter() {
            let socket = match slot {
                EquipSlot::Weapon => {
                    if weapons_drawn {
                        "hand_r"
                    } else {
                        "back_weapon"
                    }
                }
                EquipSlot::Shield => "hand_l",
                EquipSlot::Helmet => "head",
                EquipSlot::Shoulders => "shoulders",
                EquipSlot::Cloak => "back",
                EquipSlot::Armor => "chest",
                EquipSlot::Gloves => "hands",
                EquipSlot::Belt => "waist",
                EquipSlot::Legs => "legs",
                EquipSlot::Boots => "boots",
                EquipSlot::Amulet | EquipSlot::Ring1 | EquipSlot::Ring2 => {
                    continue;
                }
            };
            if let Some(model) = items.get(&worn.item_id).and_then(|i| i.model_id.clone()) {
                shown.insert(socket.to_string(), model);
            }
        }
        shown
    }
}

impl Party {
    /// Gives every member that names a class and race an RPG sheet built from
    /// `rules`, and mirrors the sheet's hit points onto the member.
    ///
    /// Members without a class and race keep their authored `max_hp` and have
    /// no sheet.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::UnknownClass`] or [`PartyError::UnknownRace`] when
    /// a definition names content that `rules` lacks.
    pub fn attach_sheets(
        &mut self,
        definition: &PartyDefinition,
        rules: &RulesContent,
    ) -> Result<(), PartyError> {
        for member in &mut self.members {
            let Some(def) = definition.members.iter().find(|d| d.id == member.id) else {
                continue;
            };
            let (Some(class_id), Some(race_id)) = (&def.class_id, &def.race_id) else {
                continue;
            };
            let class = rules
                .classes
                .get(class_id)
                .ok_or_else(|| PartyError::UnknownClass {
                    member: def.id.clone(),
                    class: class_id.clone(),
                })?;
            let race = rules
                .races
                .get(race_id)
                .ok_or_else(|| PartyError::UnknownRace {
                    member: def.id.clone(),
                    race: race_id.clone(),
                })?;
            let mut sheet = CharacterSheet::create_with(
                def.id.clone(),
                def.name.clone(),
                class,
                race,
                def.stats
                    .unwrap_or_else(|| rules.levels.system.stats.default_stats()),
                &rules.levels,
            );
            sheet.sex = def.sex;
            sheet.alignment = def.alignment;
            for item_id in class.starting_items.iter().chain(&def.starting_items) {
                // A full backpack only drops the surplus starting kit.
                if sheet.inventory.add(item_id.clone(), 0).is_err() {
                    break;
                }
            }
            sheet.known_spells.extend(def.known_spells.iter().cloned());
            // Gear the member is authored to be seen with is really worn, so
            // that taking it off changes both the numbers and the model.
            for model_id in def.equipment.values() {
                let Some(item) = rules
                    .items
                    .iter()
                    .find(|i| i.model_id.as_ref() == Some(model_id))
                else {
                    continue;
                };
                if let Some(slot) = slot_for(item, &sheet.equipment)
                    && sheet.equipment.get(slot).is_none()
                {
                    let item_id = item.id.clone();
                    sheet.equipment.put(
                        slot,
                        InventorySlot {
                            item_id,
                            charges: 0,
                        },
                    );
                }
            }
            member.max_hp = u32::from(sheet.hp.base).max(def.max_hp);
            sheet.hp = crate::stats::AttributePair16::new(
                u16::try_from(member.max_hp).unwrap_or(u16::MAX),
            );
            member.hp = member.max_hp;
            member.sheet = Some(sheet);
        }
        Ok(())
    }

    /// Spawns every member of `definition` at `spawn`, with the first as lead.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError`] if the definition is invalid.
    ///
    /// # Examples
    ///
    /// ```
    /// use acrux_domain::party::{Party, PartyDefinition};
    /// use acrux_domain::types::WorldPos;
    ///
    /// let def: PartyDefinition = ron::from_str(
    ///     r#"(members: [(id: "a", name: "Ada", model_id: "hero_knight")])"#,
    /// )
    /// .expect("valid RON");
    /// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// assert_eq!(party.lead().name, "Ada");
    /// ```
    pub fn spawn(
        definition: &PartyDefinition,
        spawn: WorldPos,
        yaw_rad: f32,
    ) -> Result<Self, PartyError> {
        definition.validate()?;
        let members: Vec<Character> = definition
            .members
            .iter()
            .map(|def| Character {
                uid: EntityUid::new(),
                id: def.id.clone(),
                name: def.name.clone(),
                model_id: def.model_id.clone(),
                hp: def.max_hp,
                max_hp: def.max_hp,
                portrait_color: def.portrait_color,
                equipment: def.equipment.clone(),
                position: spawn,
                yaw_rad,
                stealth_modifier: def.stealth_modifier,
                sheet: None,
                conditions: Vec::new(),
                sex: def.sex,
                portrait_path: def.portrait_path.clone(),
                description: def.description.clone(),
                lore: def.lore.clone(),
            })
            .collect();
        let lead_member_uid = members
            .first()
            .map(|m| m.uid)
            .ok_or(PartyError::InvalidSize(0))?;
        let gold = definition.members.iter().fold(0_u64, |acc, m| {
            acc.saturating_add(u64::from(m.starting_gold))
        });
        let gems = definition
            .members
            .iter()
            .fold(0_u32, |acc, m| acc.saturating_add(m.starting_gems));
        Ok(Self {
            members,
            lead_member_uid,
            gold,
            gems,
        })
    }

    /// All members in slot order.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// let names: Vec<&str> = party.members().iter().map(|m| m.name.as_str()).collect();
    /// assert_eq!(names, ["Ada", "Bo"]);
    /// ```
    #[must_use]
    pub fn members(&self) -> &[Character] {
        &self.members
    }

    /// Mutable access to members for movement. The roster size cannot change.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(
    /// #     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// # ).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// party.members_mut()[0].position = WorldPos::from_xyz(1.0, 0.0, 2.0);
    /// assert_eq!(party.lead().position, WorldPos::from_xyz(1.0, 0.0, 2.0));
    /// ```
    pub fn members_mut(&mut self) -> &mut [Character] {
        &mut self.members
    }

    /// Adds a member in the next free slot. The Lead Character is unchanged.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::InvalidSize`] when the party already holds
    /// [`MAX_PARTY_SIZE`] members and [`PartyError::DuplicateMember`] when the
    /// authored identifier is taken.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// let mut extra = party.lead().clone();
    /// extra.id = acrux_domain::types::ContentId::new("b").expect("valid slug");
    /// extra.uid = acrux_domain::types::EntityUid::new();
    /// party.add_member(extra).expect("room for a second member");
    /// assert_eq!(party.members().len(), 2);
    /// ```
    pub fn add_member(&mut self, member: Character) -> Result<(), PartyError> {
        if self.members.len() >= MAX_PARTY_SIZE {
            return Err(PartyError::InvalidSize(self.members.len() + 1));
        }
        if self.members.iter().any(|m| m.id == member.id) {
            return Err(PartyError::DuplicateMember(member.id));
        }
        self.members.push(member);
        Ok(())
    }

    /// Removes a member, passing the lead to the first remaining one if needed.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::UnknownMember`] for a stranger and
    /// [`PartyError::InvalidSize`] when it would leave the party empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// let ada = party.remove_member(party.lead_member_uid()).expect("two members");
    /// assert_eq!(ada.name, "Ada");
    /// assert_eq!(party.lead().name, "Bo");
    /// assert!(party.remove_member(party.lead_member_uid()).is_err());
    /// ```
    pub fn remove_member(&mut self, uid: EntityUid) -> Result<Character, PartyError> {
        let index = self
            .members
            .iter()
            .position(|m| m.uid == uid)
            .ok_or(PartyError::UnknownMember(uid))?;
        if self.members.len() <= 1 {
            return Err(PartyError::InvalidSize(0));
        }
        let member = self.members.remove(index);
        if self.lead_member_uid == uid {
            self.lead_member_uid = self.members[0].uid;
        }
        Ok(member)
    }

    /// Looks up a member by runtime identifier.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::{EntityUid, WorldPos};
    /// # let def: PartyDefinition = ron::from_str(
    /// #     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
    /// # ).expect("valid RON");
    /// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// let uid = party.members()[0].uid;
    /// assert_eq!(party.member(uid).map(|m| m.name.as_str()), Some("Ada"));
    /// assert!(party.member(EntityUid::new()).is_none());
    /// ```
    #[must_use]
    pub fn member(&self, uid: EntityUid) -> Option<&Character> {
        self.members.iter().find(|m| m.uid == uid)
    }

    /// Runtime identifier of the Lead Character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// assert_eq!(party.lead_member_uid(), party.members()[0].uid);
    /// ```
    #[must_use]
    pub const fn lead_member_uid(&self) -> EntityUid {
        self.lead_member_uid
    }

    /// Slot index (`0..6`) of the Lead Character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// assert_eq!(party.lead_slot(), 0);
    /// party.cycle_lead();
    /// assert_eq!(party.lead_slot(), 1);
    /// ```
    #[must_use]
    pub fn lead_slot(&self) -> usize {
        self.members
            .iter()
            .position(|m| m.uid == self.lead_member_uid)
            .unwrap_or(0)
    }

    /// The Lead Character.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// assert_eq!(party.lead().name, "Ada");
    /// party.set_lead_slot(1).expect("slot is occupied");
    /// assert_eq!(party.lead().name, "Bo");
    /// ```
    #[must_use]
    pub fn lead(&self) -> &Character {
        &self.members[self.lead_slot()]
    }

    /// Makes `uid` the Lead Character. Returns `true` if the lead changed.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::UnknownMember`] if `uid` is not in the party.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition, PartyError};
    /// # use acrux_domain::types::{EntityUid, WorldPos};
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// let bo = party.members()[1].uid;
    /// assert!(matches!(party.set_lead(bo), Ok(true)));
    /// assert!(matches!(party.set_lead(bo), Ok(false)));
    /// assert!(matches!(
    ///     party.set_lead(EntityUid::new()),
    ///     Err(PartyError::UnknownMember(_))
    /// ));
    /// ```
    pub fn set_lead(&mut self, uid: EntityUid) -> Result<bool, PartyError> {
        if self.member(uid).is_none() {
            return Err(PartyError::UnknownMember(uid));
        }
        let changed = self.lead_member_uid != uid;
        self.lead_member_uid = uid;
        Ok(changed)
    }

    /// Makes the member in `slot` (`0..6`) the Lead Character.
    ///
    /// # Errors
    ///
    /// Returns [`PartyError::EmptySlot`] if no member occupies `slot`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition, PartyError};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// assert!(matches!(party.set_lead_slot(1), Ok(true)));
    /// assert!(matches!(party.set_lead_slot(5), Err(PartyError::EmptySlot(5))));
    /// assert_eq!(party.lead_slot(), 1);
    /// ```
    pub fn set_lead_slot(&mut self, slot: usize) -> Result<bool, PartyError> {
        let uid = self
            .members
            .get(slot)
            .map(|m| m.uid)
            .ok_or(PartyError::EmptySlot(slot))?;
        self.set_lead(uid)
    }

    /// Advances the lead to the next slot, wrapping, and returns the new lead.
    ///
    /// # Examples
    ///
    /// ```
    /// # use acrux_domain::party::{Party, PartyDefinition};
    /// # use acrux_domain::types::WorldPos;
    /// # let def: PartyDefinition = ron::from_str(r#"(members: [
    /// #     (id: "a", name: "Ada", model_id: "hero"),
    /// #     (id: "b", name: "Bo", model_id: "hero"),
    /// # ])"#).expect("valid RON");
    /// let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("valid party");
    /// let (ada, bo) = (party.members()[0].uid, party.members()[1].uid);
    /// assert_eq!(party.cycle_lead(), bo);
    /// assert_eq!(party.cycle_lead(), ada);
    /// ```
    pub fn cycle_lead(&mut self) -> EntityUid {
        let next = (self.lead_slot() + 1) % self.members.len();
        self.lead_member_uid = self.members[next].uid;
        self.lead_member_uid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn definition(count: usize) -> PartyDefinition {
        let members = (0..count)
            .filter_map(|i| {
                let id = ContentId::new(format!("member_{i}")).ok()?;
                Some(PartyMemberDef {
                    id: id.clone(),
                    name: format!("Member {i}"),
                    model_id: id,
                    max_hp: 10,
                    portrait_color: [0.0; 3],
                    equipment: BTreeMap::new(),
                    stealth_modifier: 0,
                    class_id: None,
                    race_id: None,
                    stats: None,
                    starting_items: Vec::new(),
                    known_spells: Vec::new(),
                    in_party: true,
                    sex: Sex::default(),
                    alignment: Alignment::default(),
                    portrait_path: None,
                    description: String::new(),
                    lore_file: None,
                    lore: None,
                    starting_gold: if i == 0 { 50 } else { 0 },
                    starting_gems: 0,
                })
            })
            .collect();
        PartyDefinition {
            recruits: Vec::new(),
            members,
        }
    }

    #[test]
    fn test_party_spawn_size_bounds() {
        for bad in [0, 7] {
            assert!(matches!(
                Party::spawn(&definition(bad), WorldPos::ZERO, 0.0),
                Err(PartyError::InvalidSize(n)) if n == bad
            ));
        }
        for good in [1, 6] {
            let party = Party::spawn(&definition(good), WorldPos::ZERO, 0.0);
            assert_eq!(party.map(|p| p.members().len()).ok(), Some(good));
        }
    }

    #[test]
    fn test_party_rejects_duplicate_ids() {
        let mut def = definition(2);
        let first = def.members[0].id.clone();
        def.members[1].id = first;
        assert!(matches!(
            def.validate(),
            Err(PartyError::DuplicateMember(_))
        ));
    }

    #[test]
    fn test_party_lead_switching_by_uid_slot_and_cycle() {
        let Ok(mut party) = Party::spawn(&definition(3), WorldPos::ZERO, 0.0) else {
            panic!("valid party");
        };
        assert_eq!(party.lead_slot(), 0);
        assert!(matches!(party.set_lead_slot(2), Ok(true)));
        assert!(matches!(party.set_lead_slot(2), Ok(false)));
        assert!(matches!(
            party.set_lead_slot(5),
            Err(PartyError::EmptySlot(5))
        ));
        assert!(matches!(
            party.set_lead(EntityUid::new()),
            Err(PartyError::UnknownMember(_))
        ));
        party.cycle_lead();
        assert_eq!(party.lead_slot(), 0, "cycling wraps past the last slot");
        assert_eq!(party.gold, 50);
    }

    #[test]
    fn test_visible_equipment_follows_worn_items() -> Result<(), Box<dyn std::error::Error>> {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let rules = RulesContent::load_from_dir(&data)?;
        let definition = PartyDefinition::load_from_file(&data.join("characters.ron"))?;
        let mut party = Party::spawn(&definition, WorldPos::ZERO, 0.0)?;
        party.attach_sheets(&definition, &rules)?;
        let roland = &mut party.members_mut()[0];
        let shown = |member: &Character| {
            let models = member.visible_equipment(&rules.items);
            models.get("hand_r").map(ToString::to_string)
        };
        // The authored sword starts out worn, drawn in combat and sheathed on back out of combat.
        assert_eq!(shown(roland).as_deref(), Some("iron_longsword"));
        let sheathed = roland.visible_equipment_with_stance(&rules.items, false);
        assert_eq!(sheathed.get("hand_r"), None);
        assert_eq!(
            sheathed.get("back_weapon").map(ContentId::as_str),
            Some("iron_longsword")
        );
        assert_eq!(
            sheathed.get("back").map(ContentId::as_str),
            Some("knight_cloak")
        );
        let sheet = roland.sheet.as_mut().ok_or("sheet")?;
        assert!(sheet.equipment.take(EquipSlot::Weapon).is_some());
        assert_eq!(shown(roland), None);
        assert_eq!(
            roland
                .visible_equipment_with_stance(&rules.items, false)
                .get("back_weapon"),
            None
        );

        // Equipping gloves and belt exposes the "hands" and "waist" visual sockets.
        let sheet = roland.sheet.as_mut().ok_or("sheet")?;
        sheet.equipment.put(
            EquipSlot::Gloves,
            InventorySlot {
                item_id: ContentId::new("leather_gloves")?,
                charges: 0,
            },
        );
        sheet.equipment.put(
            EquipSlot::Belt,
            InventorySlot {
                item_id: ContentId::new("travelers_belt")?,
                charges: 0,
            },
        );
        let after_equip = roland.visible_equipment(&rules.items);
        assert_eq!(
            after_equip.get("hands").map(ContentId::as_str),
            Some("leather_gloves")
        );
        assert_eq!(
            after_equip.get("waist").map(ContentId::as_str),
            Some("travelers_belt")
        );
        Ok(())
    }

    #[test]
    fn test_migrate_party_file_converts_once_and_keeps_the_old_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let old = r#"(
            members: [(id: "a", name: "A", model_id: "m", starting_gold: 7)],
            recruits: [(id: "b", name: "B", model_id: "m")],
        )"#;
        std::fs::write(dir.path().join("party.ron"), old)?;
        assert!(migrate_party_file(dir.path())?);
        let party = PartyDefinition::load_from_file(&dir.path().join("characters.ron"))?;
        assert_eq!(party.members[0].starting_gold, 7);
        assert_eq!(party.members[0].id.as_str(), "a");
        assert_eq!(party.recruits[0].id.as_str(), "b");
        assert!(dir.path().join("party.ron.old").is_file());
        assert!(!dir.path().join("party.ron").exists());
        assert!(!migrate_party_file(dir.path())?, "nothing left to convert");
        Ok(())
    }

    #[test]
    fn test_party_spawn_and_attach_sheets_propagates_identity_alignment_and_purse()
    -> Result<(), Box<dyn std::error::Error>> {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let rules = RulesContent::load_from_dir(&data)?;
        let def = PartyDefinition::from_ron(
            r#"(characters: [
                (
                    id: "a",
                    name: "Ada",
                    model_id: "hero",
                    in_party: true,
                    sex: Female,
                    alignment: Good,
                    portrait_path: Some("assets/portraits/ada.png"),
                    description: "Paladin of the gate",
                    class_id: Some("knight"),
                    race_id: Some("human"),
                    starting_gold: 75,
                    starting_gems: 3,
                ),
                (
                    id: "b",
                    name: "Bo",
                    model_id: "hero",
                    in_party: true,
                    sex: Other,
                    alignment: Evil,
                    class_id: Some("knight"),
                    race_id: Some("human"),
                    starting_gold: 45,
                    starting_gems: 2,
                ),
            ])"#,
        )?;
        let mut party = Party::spawn(&def, WorldPos::ZERO, 0.0)?;
        party.attach_sheets(&def, &rules)?;
        assert_eq!(party.gold, 120);
        assert_eq!(party.gems, 5);
        let ada = &party.members()[0];
        assert_eq!(ada.sex, Sex::Female);
        assert_eq!(
            ada.portrait_path.as_deref(),
            Some("assets/portraits/ada.png")
        );
        assert_eq!(ada.description, "Paladin of the gate");
        let ada_sheet = ada.sheet.as_ref().ok_or("ada sheet")?;
        assert_eq!(ada_sheet.sex, Sex::Female);
        assert_eq!(ada_sheet.alignment, Alignment::Good);
        let bo_sheet = party.members()[1].sheet.as_ref().ok_or("bo sheet")?;
        assert_eq!(bo_sheet.sex, Sex::Other);
        assert_eq!(bo_sheet.alignment, Alignment::Evil);
        Ok(())
    }

    #[test]
    fn test_party_load_lore_with_valid_missing_and_traversal_paths_returns_expected()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        std::fs::create_dir_all(dir.path().join("data/lore"))?;
        std::fs::write(
            dir.path().join("data/lore/ada.ron"),
            r#"(backstory: "Born in the citadel.", profile: (title: "Knight"))"#,
        )?;
        let cases = [
            (Some("data/lore/ada.ron"), true, Some("Knight")),
            (None, true, None),
            (Some("data/lore/missing.ron"), false, None),
            (Some("../escape.ron"), false, None),
        ];
        for (lore_file, expect_ok, expected_title) in cases {
            let mut def = definition(1);
            def.members[0].lore_file = lore_file.map(ToString::to_string);
            let res = def.load_lore(dir.path());
            assert_eq!(res.is_ok(), expect_ok, "lore_file: {lore_file:?}");
            assert_eq!(
                def.members[0]
                    .lore
                    .as_ref()
                    .map(|l| l.profile.title.as_str()),
                expected_title,
                "lore_file: {lore_file:?}"
            );
        }
        Ok(())
    }
}
