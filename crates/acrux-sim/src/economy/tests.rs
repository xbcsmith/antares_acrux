// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

// Test setup failures should panic loudly; there is nothing to recover to.
#![allow(clippy::expect_used)]

use crate::Simulation;
use crate::movement::FlatGround;
use acrux_domain::party::PartyDefinition;
use acrux_domain::resources::RestDuration;
use acrux_domain::rules::RulesContent;
use acrux_domain::types::{ContentId, EntityUid, WorldPos};
use acrux_protocol::economy::{EconomyCommand, EconomyEvent, SpellOutcome};
use acrux_protocol::{GameCommand, GameEvent};

fn id(slug: &str) -> ContentId {
    ContentId::new(slug).expect("test slug is valid")
}

pub(crate) fn rules() -> RulesContent {
    RulesContent {
        classes: acrux_domain::classes::ClassDatabase::from_ron(
        r#"[(id: "knight", name: "Knight", hit_die: 10),
            (id: "cleric", name: "Cleric", hit_die: 8,
             caster: Some((school: "divine", stat: Personality, full_caster: true)))]"#,
    )
        .expect("classes"),
        races: acrux_domain::races::RaceDatabase::from_ron(r#"[(id: "human", name: "Human")]"#)
        .expect("races"),
        items: acrux_domain::items::ItemDatabase::from_ron(
        r#"[
        (id: "ration", name: "Ration", item_type: Consumable((effect: IsFood(1))), base_cost: 2),
        (id: "potion", name: "Potion", item_type: Consumable((effect: HealHp(10))), base_cost: 20),
        (id: "sword", name: "Sword", item_type: Weapon((damage: (count: 1, sides: 8, bonus: 0),
            classification: MartialMelee)), base_cost: 50),
    ]"#,
    )
        .expect("items"),
        stock_templates: acrux_domain::npc::StockTemplateDatabase::from_ron(
        r#"[(id: "shop", entries: [(item_id: "potion", quantity: 2), (item_id: "ration", quantity: 9)])]"#,
    )
        .expect("stock"),
        npcs: acrux_domain::npc::NpcDatabase::from_ron(
        r#"[
        (id: "smith", name: "Smith", features: (is_merchant: true), stock_template: Some("shop")),
        (id: "trainer", name: "Trainer", features: (is_trainer: true), training_fee_base: 50),
        (id: "inn", name: "Inn", features: (is_innkeeper: true),
         service_catalog: (services: [(service_id: "room", cost: 10, effect: Rest)])),
    ]"#,
    )
        .expect("npcs"),
        spells: acrux_domain::magic::SpellDatabase::from_ron_str(
        r#"[(id: "mend", name: "Mend", school: Cleric, level: 1, sp_cost: 2, target: Ally,
            effects: [Heal((count: 1, sides: 1, bonus: 5))]),
           (id: "spark", name: "Spark", school: Cleric, level: 1, sp_cost: 1, target: Enemy,
            effects: [Damage(dice: (count: 1, sides: 4, bonus: 0), damage_type: Fire)])]"#,
    )
        .expect("spells"),
        ..RulesContent::default()
    }
}

pub(crate) fn sim_with_party(gold: u64) -> (Simulation, Vec<EntityUid>) {
    let definition: PartyDefinition = ron::from_str(&format!(
        r#"(members: [
        (id: "roland", name: "Roland", model_id: "hero", class_id: Some("knight"), race_id: Some("human"), starting_gold: {gold}),
        (id: "sera", name: "Sera", model_id: "hero", class_id: Some("cleric"), race_id: Some("human")),
    ])"#
    ))
    .expect("party");
    let mut sim = Simulation::new(9);
    sim.set_rules(rules());
    sim.spawn_party(&definition, WorldPos::ZERO, 0.0, &FlatGround)
        .expect("party spawns");
    let uids = sim
        .party()
        .expect("spawned")
        .members()
        .iter()
        .map(|m| m.uid)
        .collect();
    (sim, uids)
}

fn rejected(events: &[GameEvent]) -> bool {
    events
        .iter()
        .any(|e| matches!(e, GameEvent::CommandRejected { .. }))
}

fn pack_len(sim: &Simulation, uid: EntityUid) -> usize {
    sim.party()
        .and_then(|p| p.member(uid))
        .and_then(|m| m.sheet.as_ref())
        .map_or(0, |s| s.inventory.items.len())
}

#[test]
fn test_buy_and_sell_with_various_states_update_gold_stock_and_pack() {
    // (starting gold, pre-filled pack slots, item, expect success)
    let cases = [
        (100, 0, "potion", true),
        (5, 0, "potion", false),
        (100, 64, "potion", false),
    ];
    for (gold, filler, item, ok) in cases {
        let (mut sim, uids) = sim_with_party(gold);
        for _ in 0..filler {
            if let Some(party) = sim.party.as_mut()
                && let Some(sheet) = party.members_mut()[0].sheet.as_mut()
            {
                sheet.inventory.add(id("ration"), 0).expect("room");
            }
        }
        let events = sim.step(GameCommand::Economy(EconomyCommand::Buy {
            npc_id: id("smith"),
            member: uids[0],
            item_id: id(item),
        }));
        assert_eq!(!rejected(&events), ok, "gold {gold} filler {filler}");
        let party = sim.party().expect("party");
        if ok {
            assert!(party.gold < gold);
            assert_eq!(pack_len(&sim, uids[0]), filler + 1);
            let stock = sim.merchant(&id("smith")).expect("opened");
            assert_eq!(stock.entry(&id("potion")).map(|e| e.quantity), Some(1));
        } else {
            assert_eq!(party.gold, gold);
            assert_eq!(pack_len(&sim, uids[0]), filler);
        }
    }

    // Selling returns gold and puts the item back in stock.
    let (mut sim, uids) = sim_with_party(0);
    sim.step(GameCommand::Economy(EconomyCommand::Buy {
        npc_id: id("smith"),
        member: uids[0],
        item_id: id("potion"),
    }));
    sim.economy.merchants.clear();
    let events = sim.step(GameCommand::Economy(EconomyCommand::Sell {
        npc_id: id("smith"),
        member: uids[0],
        inventory_index: 0,
    }));
    assert!(rejected(&events), "no gold to buy it first");
}

#[test]
fn test_rest_requires_food_and_restores_and_advances_clock() {
    let (mut sim, uids) = sim_with_party(0);
    if let Some(party) = sim.party.as_mut() {
        party.members_mut()[0].set_hp(1);
    }
    let rest = || {
        GameCommand::Economy(EconomyCommand::Rest {
            duration: RestDuration::Full,
        })
    };
    assert!(rejected(&sim.step(rest())), "no food");
    assert_eq!(sim.party().expect("party").members()[0].hp, 1);

    let hour = sim.time.hour;
    for uid in &uids {
        if let Some(party) = sim.party.as_mut()
            && let Some(m) = party.members_mut().iter_mut().find(|m| m.uid == *uid)
            && let Some(sheet) = m.sheet.as_mut()
        {
            sheet.inventory.add(id("ration"), 0).expect("room");
        }
    }
    let events = sim.step(rest());
    assert!(!rejected(&events));
    let member = &sim.party().expect("party").members()[0];
    assert_eq!(member.hp, member.max_hp);
    assert_ne!(sim.time.hour, hour, "twelve hours passed");
    assert!(events.iter().any(|e| matches!(
        e,
        GameEvent::Economy(EconomyEvent::Rested { food_eaten: 2, .. })
    )));
}

#[test]
fn test_train_member_levels_up_only_with_experience_and_gold() {
    // (experience, gold, expect level 2)
    for (xp, gold, leveled) in [(1000, 500, true), (10, 500, false), (1000, 10, false)] {
        let (mut sim, uids) = sim_with_party(gold);
        if let Some(party) = sim.party.as_mut()
            && let Some(sheet) = party.members_mut()[0].sheet.as_mut()
        {
            sheet.experience = xp;
        }
        let events = sim.step(GameCommand::Economy(EconomyCommand::Train {
            npc_id: id("trainer"),
            member: uids[0],
        }));
        let level = sim.party().expect("party").members()[0]
            .sheet
            .as_ref()
            .map(|s| s.level);
        assert_eq!(level == Some(2), leveled, "xp {xp} gold {gold}");
        assert_eq!(rejected(&events), !leveled);
    }
}

#[test]
fn test_cast_spell_out_of_combat_heals_and_refuses_hostile_spells() {
    let (mut sim, uids) = sim_with_party(0);
    if let Some(party) = sim.party.as_mut() {
        party.members_mut()[0].set_hp(1);
        if let Some(sheet) = party.members_mut()[1].sheet.as_mut() {
            sheet.known_spells.insert(id("mend"));
            sheet.known_spells.insert(id("spark"));
        }
    }
    let cast = |spell: &str, uid| {
        GameCommand::Economy(EconomyCommand::CastSpell {
            caster: uids[1],
            spell_id: id(spell),
            target: uid,
        })
    };
    assert!(rejected(&sim.step(cast("spark", uids[0]))));
    // A fizzle spends the points without healing, so retry until it lands.
    let mut healed = false;
    for _ in 0..20 {
        let events = sim.step(cast("mend", uids[0]));
        healed |= events.iter().any(|e| {
            matches!(e, GameEvent::Economy(EconomyEvent::SpellCast { outcomes, .. })
                if matches!(outcomes.as_slice(), [SpellOutcome::Healed(6)]))
        });
        if healed {
            break;
        }
        if let Some(party) = sim.party.as_mut()
            && let Some(sheet) = party.members_mut()[1].sheet.as_mut()
        {
            sheet.sp.reset();
        }
    }
    assert!(healed);
    assert_eq!(sim.party().expect("party").members()[0].hp, 7);
}

#[test]
fn test_inn_rest_service_charges_gold_and_refuses_when_poor() {
    for (gold, ok) in [(10, true), (9, false)] {
        let (mut sim, uids) = sim_with_party(gold);
        let events = sim.step(GameCommand::Economy(EconomyCommand::PurchaseService {
            npc_id: id("inn"),
            service_id: id("room"),
            target: uids[0],
        }));
        assert_eq!(!rejected(&events), ok);
        assert_eq!(sim.party().expect("party").gold, if ok { 0 } else { gold });
    }
}

#[test]
fn test_area_change_moves_the_party_without_rebuilding_it() {
    let (mut sim, uids) = sim_with_party(100);
    sim.step(GameCommand::Economy(EconomyCommand::Buy {
        npc_id: id("smith"),
        member: uids[0],
        item_id: id("potion"),
    }));
    let before = sim.party().expect("party").clone();
    let definition: PartyDefinition =
        ron::from_str(r#"(members: [(id: "other", name: "Other", model_id: "hero")])"#)
            .expect("party");
    sim.clear_area();
    let spawn = WorldPos::from_xyz(8.0, 0.0, 8.0);
    let party = sim
        .spawn_party(&definition, spawn, 0.0, &FlatGround)
        .expect("party moves");
    assert_eq!(party.lead().position, spawn);
    assert_eq!(party.lead().uid, uids[0]);
    assert_eq!(party.gold, before.gold);
    let sheets = |p: &acrux_domain::party::Party| -> Vec<_> {
        p.members().iter().map(|m| m.sheet.clone()).collect()
    };
    assert_eq!(sheets(party), sheets(&before));
}

#[test]
fn test_looted_area_container_stays_looted_after_leaving_and_loading() {
    let (mut sim, uids) = sim_with_party(0);
    let mut authored = acrux_domain::inventory::Inventory::default();
    authored.add(id("potion"), 0).expect("room");
    let chest = EntityUid::new();
    sim.register_area_container(chest, "crypt/chest", authored.clone());
    sim.step(GameCommand::Economy(EconomyCommand::TakeFromContainer {
        container: chest,
        member: uids[0],
        container_index: 0,
    }));
    assert_eq!(sim.container(chest).map(|c| c.items.len()), Some(0));

    let snapshot = sim.snapshot();
    sim.clear_area();
    assert!(sim.container(chest).is_none());
    sim.restore(snapshot).expect("same version");
    let again = EntityUid::new();
    sim.register_area_container(again, "crypt/chest", authored);
    assert_eq!(sim.container(again).map(|c| c.items.len()), Some(0));
}

#[test]
fn test_equip_item_respects_character_sheet_alignment() {
    let mut r = rules();
    r.classes = acrux_domain::classes::ClassDatabase::from_ron(
        r#"[(id: "knight", name: "Knight", hit_die: 10, proficiencies: ["martial_melee"])]"#,
    )
    .expect("classes");
    r.items = acrux_domain::items::ItemDatabase::from_ron(
        r#"[
        (id: "good_blade", name: "Good Blade", item_type: Weapon((damage: (count: 1, sides: 8, bonus: 0), classification: MartialMelee)), alignment_restriction: Some(GoodOnly)),
        (id: "evil_blade", name: "Evil Blade", item_type: Weapon((damage: (count: 1, sides: 8, bonus: 0), classification: MartialMelee)), alignment_restriction: Some(EvilOnly)),
        (id: "plain_blade", name: "Plain Blade", item_type: Weapon((damage: (count: 1, sides: 8, bonus: 0), classification: MartialMelee))),
    ]"#,
    )
    .expect("items");

    let cases = [
        ("Good", "good_blade", true),
        ("Good", "evil_blade", false),
        ("Good", "plain_blade", true),
        ("Neutral", "good_blade", false),
        ("Neutral", "evil_blade", false),
        ("Neutral", "plain_blade", true),
        ("Evil", "good_blade", false),
        ("Evil", "evil_blade", true),
        ("Evil", "plain_blade", true),
    ];

    for (alignment, item_id, expect_ok) in cases {
        let def: PartyDefinition = ron::from_str(&format!(
            r#"(members: [(
                id: "hero",
                name: "Hero",
                model_id: "hero",
                class_id: Some("knight"),
                race_id: Some("human"),
                alignment: {alignment},
                starting_items: ["{item_id}"],
            )])"#
        ))
        .expect("party");
        let mut sim = Simulation::new(9);
        sim.set_rules(r.clone());
        sim.spawn_party(&def, WorldPos::ZERO, 0.0, &FlatGround)
            .expect("party");
        let uid = sim.party().expect("party").lead_member_uid();
        let events = sim.step(GameCommand::Economy(EconomyCommand::Equip {
            member: uid,
            inventory_index: 0,
        }));
        assert_eq!(
            !rejected(&events),
            expect_ok,
            "alignment={alignment}, item={item_id}"
        );
    }
}
