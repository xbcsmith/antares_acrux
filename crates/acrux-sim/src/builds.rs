// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Character builds: point-buy creation, feats, and multiclass level-ups.
//!
//! Builds are refused while a fight is under way. Automatic leveling after
//! combat (`award_experience`) is unchanged: it advances the primary class on
//! the primary class's experience curve, which is also the curve
//! [`acrux_domain::multiclass::level_up_in_class`] uses, so a multiclassed
//! character keeps leveling in the primary class on its own. Levels in any
//! other class need an explicit `LevelUpInClass`.

use crate::Simulation;
use crate::economy::sync_hp;
use crate::simulation::rejected;
use acrux_domain::multiclass::level_up_in_class;
use acrux_domain::party::Character;
use acrux_domain::point_buy::{PointBuyRules, create_character};
use acrux_domain::types::EntityUid;
use acrux_protocol::GameEvent;
use acrux_protocol::build::{BuildCommand, BuildEvent};
use rand::RngExt;
use std::collections::BTreeMap;

/// Portrait tint of a freshly created character.
const NEW_PORTRAIT_COLOR: [f32; 3] = [0.45, 0.5, 0.6];

impl Simulation {
    /// Handles one build command.
    pub(crate) fn handle_build(&mut self, command: BuildCommand, events: &mut Vec<GameEvent>) {
        match self.run_build(command) {
            Ok(out) => events.extend(out.into_iter().map(GameEvent::Build)),
            Err(reason) => events.push(rejected(&reason)),
        }
    }

    fn run_build(&mut self, command: BuildCommand) -> Result<Vec<BuildEvent>, String> {
        if self.combat_active() {
            return Err("not while a fight is under way".to_string());
        }
        match command {
            BuildCommand::CreateCharacter {
                id,
                name,
                class_id,
                race_id,
                allocation,
                alignment,
                sex,
                description,
                portrait_path,
                model_id,
                join_party,
            } => {
                if !join_party {
                    return Err(
                        "there is no reserve roster; new characters must join the party"
                            .to_string(),
                    );
                }
                let rules = self.rules.clone();
                let class = rules
                    .classes
                    .get(&class_id)
                    .ok_or_else(|| format!("unknown class '{class_id}'"))?;
                let race = rules
                    .races
                    .get(&race_id)
                    .ok_or_else(|| format!("unknown race '{race_id}'"))?;
                let mut sheet = create_character(
                    id.clone(),
                    name.clone(),
                    class,
                    race,
                    &allocation,
                    &PointBuyRules::default(),
                    alignment,
                    sex,
                    &rules.levels,
                )
                .map_err(|e| e.to_string())?;
                for item in &class.starting_items {
                    // A full backpack only drops the surplus starting kit.
                    if sheet.inventory.add(item.clone(), 0).is_err() {
                        break;
                    }
                }
                let party = self.party.as_mut().ok_or("there is no party")?;
                let lead = party.lead();
                let max_hp = u32::from(sheet.hp.base);
                let resolved_model_id = model_id.unwrap_or_else(|| lead.model_id.clone());
                let member = Character {
                    uid: EntityUid::new(),
                    id,
                    name: name.clone(),
                    model_id: resolved_model_id,
                    hp: max_hp,
                    max_hp,
                    portrait_color: NEW_PORTRAIT_COLOR,
                    equipment: BTreeMap::new(),
                    position: lead.position,
                    yaw_rad: lead.yaw_rad,
                    stealth_modifier: 0,
                    sheet: Some(sheet),
                    conditions: Vec::new(),
                    sex,
                    portrait_path,
                    description,
                    lore: None,
                };
                let uid = member.uid;
                party.add_member(member).map_err(|e| e.to_string())?;
                Ok(vec![BuildEvent::CharacterCreated { member: uid, name }])
            }
            BuildCommand::TakeFeat { member, feat_id } => {
                let rules = self.rules.clone();
                let sheet = self.sheet_mut(member)?;
                rules
                    .feats
                    .take_feat(sheet, &feat_id, &rules)
                    .map_err(|e| e.to_string())?;
                if let Some(character) = self
                    .party
                    .as_mut()
                    .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == member))
                {
                    sync_hp(character);
                }
                Ok(vec![BuildEvent::FeatTaken { member, feat_id }])
            }
            BuildCommand::LevelUpInClass { member, class_id } => {
                let rules = self.rules.clone();
                let rng = &mut self.rng;
                let mut roll = |sides: u8| -> u8 {
                    u8::try_from(rng.random_range(1..=u32::from(sides.max(1)))).unwrap_or(1)
                };
                let character = self
                    .party
                    .as_mut()
                    .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == member))
                    .ok_or("that is not a party member")?;
                let sheet = character.sheet.as_mut().ok_or("that member has no sheet")?;
                let up = level_up_in_class(sheet, &class_id, &rules, &mut roll)
                    .map_err(|e| e.to_string())?;
                sync_hp(character);
                Ok(vec![BuildEvent::LeveledUp {
                    member,
                    class_id: up.class_id,
                    level: up.level,
                    hp_gained: up.hp_gained,
                    sp_gained: up.sp_gained,
                    class_levels: up.class_levels,
                }])
            }
        }
    }

    fn sheet_mut(
        &mut self,
        member: EntityUid,
    ) -> Result<&mut acrux_domain::character::CharacterSheet, String> {
        self.party
            .as_mut()
            .and_then(|p| p.members_mut().iter_mut().find(|m| m.uid == member))
            .ok_or_else(|| "that is not a party member".to_string())?
            .sheet
            .as_mut()
            .ok_or_else(|| "that member has no sheet".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acrux_domain::items::types::Alignment;
    use acrux_domain::party::PartyDefinition;
    use acrux_domain::rules::RulesContent;
    use acrux_domain::stats::{AttributePair, Stats};
    use acrux_domain::types::{ContentId, WorldPos};
    use acrux_protocol::GameCommand;
    use std::path::Path;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn id(slug: &str) -> Result<ContentId, Box<dyn std::error::Error>> {
        Ok(ContentId::new(slug)?)
    }

    /// A one-member knight party over the test campaign rules plus feats.
    fn sim() -> Result<(Simulation, EntityUid), Box<dyn std::error::Error>> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/test_campaign/data");
        let mut rules = RulesContent::load_from_dir(&dir)?;
        rules.feats = acrux_domain::feats::FeatDatabase::from_ron(
            r#"[(id: "tough", name: "Tough"),
                (id: "other", name: "Other"),
                (id: "veteran", name: "Veteran", prerequisites: [MinLevel(4)])]"#,
        )?;
        let mut sim = Simulation::new(5);
        sim.set_rules(rules);
        let def: PartyDefinition = ron::from_str(
            r#"(members: [(id: "a", name: "Ada", model_id: "hero",
                class_id: Some("knight"), race_id: Some("human"))])"#,
        )?;
        sim.spawn_party(&def, WorldPos::ZERO, 0.0, &crate::FlatGround)?;
        let uid = sim.party().ok_or("party")?.lead_member_uid();
        Ok((sim, uid))
    }

    fn scores(value: u8) -> Stats {
        let mut stats = Stats::default();
        for attribute in [
            acrux_domain::stats::Attribute::Might,
            acrux_domain::stats::Attribute::Intellect,
            acrux_domain::stats::Attribute::Personality,
            acrux_domain::stats::Attribute::Endurance,
            acrux_domain::stats::Attribute::Speed,
            acrux_domain::stats::Attribute::Accuracy,
            acrux_domain::stats::Attribute::Luck,
        ] {
            *stats.get_mut(attribute) = AttributePair::new(value);
        }
        stats
    }

    #[test]
    fn test_create_character_with_various_requests_accepts_or_rejects() -> TestResult {
        // (class, score, join_party, expect_created)
        let cases = [
            ("knight", 10, true, true),
            ("knight", 15, true, false),
            ("knight", 7, true, false),
            ("knight", 10, false, false),
            ("nonesuch", 10, true, false),
        ];
        for (class, score, join_party, expect) in cases {
            let (mut sim, _) = sim()?;
            let events = sim.step(GameCommand::Build(BuildCommand::CreateCharacter {
                id: id("bo")?,
                name: "Bo".to_string(),
                class_id: id(class)?,
                race_id: id("human")?,
                allocation: scores(score),
                alignment: Alignment::default(),
                sex: acrux_domain::character::Sex::default(),
                description: String::new(),
                portrait_path: None,
                model_id: None,
                join_party,
            }));
            let created = matches!(
                events.as_slice(),
                [GameEvent::Build(BuildEvent::CharacterCreated { .. })]
            );
            assert_eq!(created, expect, "case {class} {score} {join_party}");
            let size = sim.party().map_or(0, |p| p.members().len());
            assert_eq!(size, if expect { 2 } else { 1 });
        }
        Ok(())
    }

    #[test]
    fn test_take_feat_with_slots_and_prerequisites_follows_the_rules() -> TestResult {
        let (mut sim, hero) = sim()?;
        // (feat, error fragment when refused). Level 1 has one slot.
        let cases = [
            ("veteran", Some("unmet prerequisite")),
            ("nonesuch", Some("Unknown feat")),
            ("tough", None),
            ("tough", Some("already held")),
            ("other", Some("No free feat slot")),
        ];
        for (feat, refusal) in cases {
            let events = sim.step(GameCommand::Build(BuildCommand::TakeFeat {
                member: hero,
                feat_id: id(feat)?,
            }));
            match (events.as_slice(), refusal) {
                ([GameEvent::Build(BuildEvent::FeatTaken { .. })], None) => {}
                ([GameEvent::CommandRejected { reason }], Some(fragment)) => {
                    assert!(reason.contains(fragment), "{feat}: {reason}");
                }
                other => panic!("{feat}: unexpected {other:?}"),
            }
        }
        Ok(())
    }

    #[test]
    fn test_level_up_in_class_multiclasses_up_to_three_classes() -> TestResult {
        let (mut sim, hero) = sim()?;
        if let Some(sheet) = sim
            .party
            .as_mut()
            .and_then(|p| p.members_mut().first_mut())
            .and_then(|m| m.sheet.as_mut())
        {
            sheet.experience = 1_000_000;
        }
        // (class, expected levels per class after, refused)
        let cases = [
            ("knight", vec![("knight", 2)], false),
            ("rogue", vec![("knight", 2), ("rogue", 1)], false),
            (
                "mage",
                vec![("knight", 2), ("rogue", 1), ("mage", 1)],
                false,
            ),
            ("ranger", Vec::new(), true),
            (
                "rogue",
                vec![("knight", 2), ("rogue", 2), ("mage", 1)],
                false,
            ),
        ];
        for (class, split, refused) in cases {
            let before = sim.combatant_health(hero).map_or(0, |(_, max)| max);
            let events = sim.step(GameCommand::Build(BuildCommand::LevelUpInClass {
                member: hero,
                class_id: id(class)?,
            }));
            if refused {
                assert!(
                    matches!(events.as_slice(), [GameEvent::CommandRejected { .. }]),
                    "{class}: {events:?}"
                );
                continue;
            }
            let [
                GameEvent::Build(BuildEvent::LeveledUp {
                    hp_gained,
                    class_levels,
                    ..
                }),
            ] = events.as_slice()
            else {
                panic!("{class}: {events:?}");
            };
            let want: Vec<(ContentId, u32)> = split
                .iter()
                .map(|(c, n)| Ok((id(c)?, *n)))
                .collect::<Result<_, Box<dyn std::error::Error>>>()?;
            assert_eq!(*class_levels, want, "{class}");
            let after = sim.combatant_health(hero).map_or(0, |(_, max)| max);
            assert_eq!(after, before + u32::from(*hp_gained), "{class} max hp sync");
        }
        let sp = sim
            .party()
            .and_then(|p| p.member(hero))
            .and_then(|m| m.sheet.as_ref())
            .map_or(0, |s| s.sp.base);
        assert!(sp > 0, "the mage level grants spell points");
        Ok(())
    }
}
