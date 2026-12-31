// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! View-models for the inventory, equipment, and character sheet screens.
//!
//! These read domain data and produce plain rows; drawing them is the job of
//! the `draw_*` modules, so every flag a button depends on is testable here.

use acrux_domain::character::{CharacterLore, Sex};
use acrux_domain::inventory::{EquipSlot, Inventory};
use acrux_domain::items::types::Alignment;
use acrux_domain::items::{
    Item, ItemDatabase, ItemType, Wearer, armor_class_bonus, can_equip, slot_for,
};
use acrux_domain::party::Character;
use acrux_domain::proficiency::effective_proficiencies;
use acrux_domain::rules::RulesContent;
use acrux_domain::stats::Attribute;
use acrux_domain::types::{ContentId, EntityUid};
use std::collections::BTreeSet;

/// Short label for the kind of an item.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::item_kind_label;
/// use acrux_domain::items::ItemDatabase;
/// use acrux_domain::types::ContentId;
///
/// let items = ItemDatabase::from_ron(
///     r#"[(id: "ration", name: "Ration", item_type: Consumable((effect: IsFood(1))), base_cost: 2)]"#,
/// )
/// .expect("valid items");
/// let item = items.get(&ContentId::new("ration").expect("slug")).expect("defined");
/// assert_eq!(item_kind_label(item), "Consumable");
/// ```
#[must_use]
pub const fn item_kind_label(item: &Item) -> &'static str {
    match item.item_type {
        ItemType::Weapon(_) => "Weapon",
        ItemType::Armor(_) => "Armor",
        ItemType::Accessory(_) => "Accessory",
        ItemType::Consumable(_) => "Consumable",
        ItemType::Ammo(_) => "Ammo",
        ItemType::Quest(_) => "Quest",
    }
}

/// One backpack line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemRow {
    /// Backpack index the commands refer to.
    pub index: usize,
    /// Item definition.
    pub item_id: ContentId,
    /// Display name, or the identifier when the item is undefined.
    pub name: String,
    /// Short kind label.
    pub kind: &'static str,
    /// Remaining charges, `0` for uncharged items.
    pub charges: u8,
    /// The slot it would take, or why it cannot be worn.
    pub equip: Result<EquipSlot, String>,
    /// Whether it can be used (a consumable).
    pub usable: bool,
    /// Whether it can be dropped or sold (not a key item).
    pub discardable: bool,
}

/// One equipment slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotRow {
    /// The slot.
    pub slot: EquipSlot,
    /// Slot label.
    pub label: &'static str,
    /// Equipped item, if any, as `(identifier, name)`.
    pub item: Option<(ContentId, String)>,
}

/// Label of an equipment slot.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::slot_label;
/// use acrux_domain::inventory::EquipSlot;
///
/// assert_eq!(slot_label(EquipSlot::Helmet), "Head");
/// ```
#[must_use]
pub const fn slot_label(slot: EquipSlot) -> &'static str {
    match slot {
        EquipSlot::Weapon => "Weapon",
        EquipSlot::Shield => "Shield",
        EquipSlot::Helmet => "Head",
        EquipSlot::Shoulders => "Shoulders",
        EquipSlot::Cloak => "Cloak",
        EquipSlot::Armor => "Body",
        EquipSlot::Gloves => "Hands",
        EquipSlot::Belt => "Waist",
        EquipSlot::Legs => "Legs",
        EquipSlot::Boots => "Feet",
        EquipSlot::Amulet => "Amulet",
        EquipSlot::Ring1 => "Ring 1",
        EquipSlot::Ring2 => "Ring 2",
    }
}

/// Header of the character sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetSummary {
    /// Display name.
    pub name: String,
    /// Class and race, such as `"Human Knight"`.
    pub title: String,
    /// Biological sex / gender presentation.
    pub sex: Sex,
    /// Moral alignment.
    pub alignment: Alignment,
    /// Compact one-line character description.
    pub description: String,
    /// Explicit campaign-relative HUD portrait image path.
    pub portrait_path: Option<String>,
    /// Resolved external character lore, if any.
    pub lore: Option<CharacterLore>,
    /// Level.
    pub level: u32,
    /// Experience.
    pub experience: u64,
    /// Experience needed for the next level.
    pub next_level_xp: u64,
    /// Hit points as `(current, max)`.
    pub hp: (u32, u32),
    /// Spell points as `(current, max)`.
    pub sp: (u32, u32),
    /// Primary attributes as `(name, current, base)`.
    pub stats: Vec<(&'static str, u8, u8)>,
    /// Armor class bonus from worn items.
    pub armor_bonus: i32,
}

/// Everything the inventory screen shows for one member.
#[derive(Debug, Clone, PartialEq)]
pub struct InventoryView {
    /// The member.
    pub member: EntityUid,
    /// Backpack lines in order.
    pub rows: Vec<ItemRow>,
    /// All equipment slots in display order.
    pub slots: Vec<SlotRow>,
    /// Character sheet header, when the member has a sheet.
    pub summary: Option<SheetSummary>,
    /// Whether the backpack is full.
    pub full: bool,
}

/// The proficiencies and forbidden item tags that gate what a member can wear.
fn wearer_sets(
    character: &Character,
    rules: &RulesContent,
) -> (BTreeSet<ContentId>, BTreeSet<String>) {
    let Some(sheet) = &character.sheet else {
        return Default::default();
    };
    let class = rules.classes.get(&sheet.class_id);
    let race = rules.races.get(&sheet.race_id);
    let proficiencies = effective_proficiencies(
        class.map_or(&[][..], |c| c.proficiencies.as_slice()),
        race.map_or(&[][..], |r| r.proficiencies.as_slice()),
    );
    let forbidden = race
        .map(|r| r.incompatible_item_tags.iter().cloned().collect())
        .unwrap_or_default();
    (proficiencies, forbidden)
}

/// The slot `item` would take for `character`, or the reason it cannot be worn.
///
/// # Errors
///
/// Returns the human-readable reason: a missing proficiency, alignment, race
/// restriction, or that the item is not wearable at all.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::equip_status;
/// use acrux_domain::items::ItemDatabase;
/// use acrux_domain::party::{Party, PartyDefinition};
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::types::WorldPos;
///
/// let def: PartyDefinition = ron::from_str(
///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
/// ).expect("valid RON");
/// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
/// let items = ItemDatabase::from_ron(
///     r#"[(id: "ration", name: "Ration", item_type: Consumable((effect: IsFood(1))), base_cost: 2)]"#,
/// )
/// .expect("valid items");
/// let id = acrux_domain::types::ContentId::new("ration").expect("slug");
/// let ration = items.get(&id).expect("defined");
/// // A member without a character sheet cannot wear anything.
/// let status = equip_status(ration, party.lead(), &RulesContent::default());
/// assert_eq!(status, Err("has no character sheet".to_string()));
/// ```
pub fn equip_status(
    item: &Item,
    character: &Character,
    rules: &RulesContent,
) -> Result<EquipSlot, String> {
    let Some(sheet) = &character.sheet else {
        return Err("has no character sheet".to_string());
    };
    let (proficiencies, forbidden_tags) = wearer_sets(character, rules);
    can_equip(
        item,
        Wearer {
            proficiencies: &proficiencies,
            alignment: sheet.alignment,
            forbidden_tags: &forbidden_tags,
        },
    )
    .map_err(|e| e.to_string())?;
    slot_for(item, &sheet.equipment).ok_or_else(|| "cannot be worn".to_string())
}

/// Builds the rows for a backpack.
#[must_use]
pub fn item_rows(
    inventory: &Inventory,
    character: &Character,
    rules: &RulesContent,
) -> Vec<ItemRow> {
    inventory
        .items
        .iter()
        .enumerate()
        .map(|(index, slot)| match rules.items.get(&slot.item_id) {
            Some(item) => ItemRow {
                index,
                item_id: slot.item_id.clone(),
                name: item.name.clone(),
                kind: item_kind_label(item),
                charges: slot.charges,
                equip: equip_status(item, character, rules),
                usable: matches!(item.item_type, ItemType::Consumable(_)),
                discardable: !item.is_key_item(),
            },
            None => ItemRow {
                index,
                item_id: slot.item_id.clone(),
                name: slot.item_id.to_string(),
                kind: "Unknown",
                charges: slot.charges,
                equip: Err("is not defined".to_string()),
                usable: false,
                discardable: true,
            },
        })
        .collect()
}

fn equipment_rows(character: &Character, items: &ItemDatabase) -> Vec<SlotRow> {
    EquipSlot::ALL
        .into_iter()
        .map(|slot| SlotRow {
            slot,
            label: slot_label(slot),
            item: character
                .sheet
                .as_ref()
                .and_then(|s| s.equipment.get(slot))
                .map(|held| {
                    let name = items
                        .get(&held.item_id)
                        .map_or_else(|| held.item_id.to_string(), |i| i.name.clone());
                    (held.item_id.clone(), name)
                }),
        })
        .collect()
}

/// Builds the character sheet header.
#[must_use]
pub fn sheet_summary(character: &Character, rules: &RulesContent) -> Option<SheetSummary> {
    let sheet = character.sheet.as_ref()?;
    let class = rules
        .classes
        .get(&sheet.class_id)
        .map_or_else(|| sheet.class_id.to_string(), |c| c.name.clone());
    let race = rules
        .races
        .get(&sheet.race_id)
        .map_or_else(|| sheet.race_id.to_string(), |r| r.name.clone());
    let stat = |name, attribute: Attribute| {
        let pair = sheet.stats.get(attribute);
        (name, pair.current, pair.base)
    };
    Some(SheetSummary {
        name: character.name.clone(),
        title: format!("{race} {class}"),
        sex: character.sex,
        alignment: sheet.alignment,
        description: character.description.clone(),
        portrait_path: character.portrait_path.clone(),
        lore: character.lore.clone(),
        level: sheet.level,
        experience: sheet.experience,
        next_level_xp: rules.levels.xp_for_level(&sheet.class_id, sheet.level + 1),
        hp: (character.hp, character.max_hp),
        sp: (u32::from(sheet.sp.current), u32::from(sheet.sp.base)),
        stats: vec![
            stat("Might", Attribute::Might),
            stat("Intellect", Attribute::Intellect),
            stat("Personality", Attribute::Personality),
            stat("Endurance", Attribute::Endurance),
            stat("Speed", Attribute::Speed),
            stat("Accuracy", Attribute::Accuracy),
            stat("Luck", Attribute::Luck),
        ],
        armor_bonus: armor_class_bonus(&sheet.equipment, &rules.items),
    })
}

/// Builds the inventory screen for `character`, or `None` without a sheet.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::inventory_view;
/// use acrux_domain::party::{Party, PartyDefinition};
/// use acrux_domain::rules::RulesContent;
/// use acrux_domain::types::WorldPos;
///
/// let def: PartyDefinition = ron::from_str(
///     r#"(members: [(id: "a", name: "Ada", model_id: "hero")])"#,
/// ).expect("valid RON");
/// let party = Party::spawn(&def, WorldPos::ZERO, 0.0).expect("party");
/// // No class and race, so no sheet and nothing to show.
/// assert!(inventory_view(party.lead(), &RulesContent::default()).is_none());
/// ```
#[must_use]
pub fn inventory_view(character: &Character, rules: &RulesContent) -> Option<InventoryView> {
    let sheet = character.sheet.as_ref()?;
    Some(InventoryView {
        member: character.uid,
        rows: item_rows(&sheet.inventory, character, rules),
        slots: equipment_rows(character, &rules.items),
        summary: sheet_summary(character, rules),
        full: sheet.inventory.is_full(),
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Tests read checked-in fixtures; a failure is the assertion.
mod tests {
    use super::*;
    use crate::screens::test_support::{rules, test_party};

    #[test]
    fn test_inventory_view_equip_flags_follow_proficiency_and_slots() {
        let rules = rules();
        let party = test_party(&rules);
        // Roland the knight carries a halberd, a potion, and a ration.
        let knight = party.lead();
        let view = inventory_view(knight, &rules).expect("knight has a sheet");
        let by_name = |id: &str| {
            view.rows
                .iter()
                .find(|r| r.item_id.as_str() == id)
                .expect("item in backpack")
        };
        let cases = [("halberd", true, false), ("healing_potion", false, true)];
        for (id, wearable, usable) in cases {
            let row = by_name(id);
            assert_eq!(row.equip.is_ok(), wearable, "{id}: {:?}", row.equip);
            assert_eq!(row.usable, usable, "{id}");
        }
        assert_eq!(view.slots.len(), EquipSlot::ALL.len());
        assert!(view.summary.is_some());
    }

    #[test]
    fn test_inventory_view_populates_identity_alignment_description_and_lore() {
        let rules = rules();
        let campaign_root =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign");
        let mut def = crate::screens::test_support::test_party_definition();
        def.load_lore(&campaign_root)
            .expect("test campaign lore loads");
        let mut party =
            acrux_domain::party::Party::spawn(&def, acrux_domain::types::WorldPos::ZERO, 0.0)
                .expect("party spawns");
        party.attach_sheets(&def, &rules).expect("sheets attach");

        let roland = party.lead();
        let view = inventory_view(roland, &rules).expect("roland has a sheet");
        let summary = view.summary.expect("roland has a summary");
        assert_eq!(summary.sex, Sex::Male);
        assert_eq!(summary.alignment, Alignment::Good);
        assert!(!summary.description.is_empty());
        assert_eq!(
            summary.portrait_path.as_deref(),
            Some("assets/portraits/roland.png")
        );
        let lore = summary.lore.expect("roland has lore");
        assert!(!lore.backstory.is_empty());
    }

    #[test]
    fn test_equip_status_enforces_character_alignment_restrictions() {
        let rules = rules();
        let mut party = test_party(&rules);
        let items = ItemDatabase::from_ron(
            r#"[
                (
                    id: "holy_blade",
                    name: "Holy Blade",
                    item_type: Weapon((damage: (count: 1, sides: 8, bonus: 0), classification: MartialMelee)),
                    alignment_restriction: Some(GoodOnly),
                    base_cost: 100
                ),
                (
                    id: "dark_blade",
                    name: "Dark Blade",
                    item_type: Weapon((damage: (count: 1, sides: 8, bonus: 0), classification: MartialMelee)),
                    alignment_restriction: Some(EvilOnly),
                    base_cost: 100
                ),
                (
                    id: "plain_blade",
                    name: "Plain Blade",
                    item_type: Weapon((damage: (count: 1, sides: 8, bonus: 0), classification: MartialMelee)),
                    base_cost: 50
                )
            ]"#,
        )
        .expect("valid alignment test items");

        let holy = items
            .get(&ContentId::new("holy_blade").expect("slug"))
            .expect("holy_blade");
        let dark = items
            .get(&ContentId::new("dark_blade").expect("slug"))
            .expect("dark_blade");
        let plain = items
            .get(&ContentId::new("plain_blade").expect("slug"))
            .expect("plain_blade");

        let lead_uid = party.lead_member_uid();
        let cases = [
            (Alignment::Good, true, false, true),
            (Alignment::Neutral, false, false, true),
            (Alignment::Evil, false, true, true),
        ];
        for (alignment, can_holy, can_dark, can_plain) in cases {
            let knight = party
                .members_mut()
                .iter_mut()
                .find(|m| m.uid == lead_uid)
                .expect("lead");
            knight.sheet.as_mut().expect("sheet").alignment = alignment;
            assert_eq!(
                equip_status(holy, knight, &rules).is_ok(),
                can_holy,
                "{alignment:?} holy"
            );
            assert_eq!(
                equip_status(dark, knight, &rules).is_ok(),
                can_dark,
                "{alignment:?} dark"
            );
            assert_eq!(
                equip_status(plain, knight, &rules).is_ok(),
                can_plain,
                "{alignment:?} plain"
            );
        }
    }
}
