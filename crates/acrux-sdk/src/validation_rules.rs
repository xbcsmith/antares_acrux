// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Cross-reference and tactical-value validation of the rules databases.

use crate::database::ContentDatabase;
use crate::editor::dialogue_ops::{self, ServiceDialogueStatus, TargetSlot};
use crate::validation_error::CampaignValidationError;
use acrux_domain::areas::AreaDefinition;
use acrux_domain::dialogue::{CheckKind, DialogueAction, DialogueCondition};
use acrux_domain::interaction::ActorKind;
use acrux_domain::items::types::{ConsumableEffect, ItemType};
use acrux_domain::magic::SpellEffect;
use acrux_domain::quest::{QuestObjective, QuestReward};
use acrux_domain::rules::RulesContent;
use acrux_domain::tactics::AoeShape;
use acrux_domain::types::ContentId;

type Findings = Vec<CampaignValidationError>;

/// Collects missing-reference findings for one source definition.
struct Refs<'a> {
    rules: &'a RulesContent,
    db: &'a ContentDatabase,
    kind: &'static str,
    id: String,
    out: &'a mut Findings,
}

impl Refs<'_> {
    fn push(&mut self, field: &'static str, target_kind: &'static str, target: &ContentId) {
        self.out
            .push(CampaignValidationError::UnknownRulesReference {
                source_kind: self.kind,
                source_id: self.id.clone(),
                field,
                target_kind,
                target_id: target.clone(),
            });
    }

    fn item(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.items.get(id).is_none() {
            self.push(field, "item", id);
        }
    }

    fn spell(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.spells.get(id).is_none() {
            self.push(field, "spell", id);
        }
    }

    fn condition(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.conditions.get(id).is_none() {
            self.push(field, "condition", id);
        }
    }

    fn quest(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.quests.get(id).is_none() {
            self.push(field, "quest", id);
        }
    }

    fn skill(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.skills.get(id).is_none() {
            self.push(field, "skill", id);
        }
    }

    fn class(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.classes.get(id).is_none() {
            self.push(field, "class", id);
        }
    }

    fn race(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.races.get(id).is_none() {
            self.push(field, "race", id);
        }
    }

    fn companion(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.companions.get(id).is_none() {
            self.push(field, "companion", id);
        }
    }

    fn npc(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.npcs.get(id).is_none() {
            self.push(field, "npc", id);
        }
    }

    fn monster(&mut self, field: &'static str, id: &ContentId) {
        if self.rules.monsters.get(id).is_none() {
            self.push(field, "monster", id);
        }
    }

    fn area(&mut self, field: &'static str, id: &ContentId) {
        if !self.db.areas.contains_key(id) {
            self.push(field, "area", id);
        }
    }

    fn model(&mut self, field: &'static str, id: &ContentId) {
        if !self.db.models.contains(id) {
            self.push(field, "model", id);
        }
    }
}

/// Why `shape` cannot be a template, if it cannot.
fn aoe_problem(shape: &AoeShape) -> Option<String> {
    let dims: Vec<(&str, f32)> = match *shape {
        AoeShape::Sphere { radius_m } => vec![("radius_m", radius_m)],
        AoeShape::Cone {
            length_m,
            angle_deg,
        } => {
            if !(angle_deg.is_finite() && angle_deg > 0.0 && angle_deg < 360.0) {
                return Some(format!("cone angle_deg {angle_deg} must be in (0, 360)"));
            }
            vec![("length_m", length_m)]
        }
        AoeShape::Line { length_m, width_m } => vec![("length_m", length_m), ("width_m", width_m)],
        AoeShape::Cylinder { radius_m, height_m } => {
            vec![("radius_m", radius_m), ("height_m", height_m)]
        }
    };
    dims.into_iter()
        .find(|(_, v)| !(v.is_finite() && *v > 0.0))
        .map(|(name, v)| format!("area {name} {v} must be positive"))
}

fn tactical(
    out: &mut Findings,
    kind: &'static str,
    id: &ContentId,
    reach: Option<f32>,
    range: Option<f32>,
    aoe: Option<&AoeShape>,
) {
    let mut problem = |reason: String| {
        out.push(CampaignValidationError::InvalidTacticalValue {
            source_kind: kind,
            source_id: id.to_string(),
            reason,
        });
    };
    if let Some(r) = reach
        && !(r.is_finite() && r > 0.0)
    {
        problem(format!("reach_m {r} must be positive"));
    }
    if let Some(r) = range {
        if !(r.is_finite() && r >= 0.0) {
            problem(format!("range_m {r} must not be negative"));
        } else if let Some(reach) = reach
            && r < reach
        {
            problem(format!("range_m {r} is shorter than reach_m {reach}"));
        }
    }
    if let Some(shape) = aoe
        && let Some(reason) = aoe_problem(shape)
    {
        problem(reason);
    }
}

fn check_condition(refs: &mut Refs<'_>, condition: &DialogueCondition) {
    match condition {
        DialogueCondition::HasQuest(q)
        | DialogueCondition::CompletedQuest(q)
        | DialogueCondition::QuestStage { quest_id: q, .. } => refs.quest("conditions", q),
        DialogueCondition::HasItem { item_id, .. } => refs.item("conditions", item_id),
        DialogueCondition::SkillCheck { skill_id, .. } => refs.skill("conditions", skill_id),
        DialogueCondition::Class(c) => refs.class("conditions", c),
        DialogueCondition::Race(r) => refs.race("conditions", r),
        DialogueCondition::CompanionApproval { companion_id, .. } => {
            refs.companion("conditions", companion_id);
        }
        DialogueCondition::All(list) | DialogueCondition::Any(list) => {
            for c in list {
                check_condition(refs, c);
            }
        }
        DialogueCondition::Not(inner) => check_condition(refs, inner),
        _ => {}
    }
}

fn check_action(refs: &mut Refs<'_>, action: &DialogueAction) {
    match action {
        DialogueAction::StartQuest(q) | DialogueAction::CompleteQuestStage { quest_id: q, .. } => {
            refs.quest("actions", q);
        }
        DialogueAction::GiveItem { item_id, .. } | DialogueAction::TakeItem { item_id, .. } => {
            refs.item("actions", item_id);
        }
        DialogueAction::LearnSpell(s) => refs.spell("actions", s),
        DialogueAction::ModifyApproval { companion_id, .. } => {
            refs.companion("actions", companion_id);
        }
        DialogueAction::OpenInn(n)
        | DialogueAction::OpenMerchant(n)
        | DialogueAction::OpenTemple(n)
        | DialogueAction::OpenTraining(n)
        | DialogueAction::OpenSkillTraining(n) => refs.npc("actions", n),
        DialogueAction::AddJournalEntry { id, title, .. } => {
            if id.trim().is_empty() {
                refs.out.push(CampaignValidationError::InvalidConfigValue {
                    field: "dialogue.actions.id".to_string(),
                    reason: "AddJournalEntry id must not be empty".to_string(),
                });
            }
            if title.trim().is_empty() {
                refs.out.push(CampaignValidationError::InvalidConfigValue {
                    field: "dialogue.actions.title".to_string(),
                    reason: "AddJournalEntry title must not be empty".to_string(),
                });
            }
        }
        DialogueAction::RevealAreaMap {
            area_id, radius_m, ..
        } => {
            if refs.db.area(area_id).is_none() {
                refs.push("actions", "area", area_id);
            }
            if !radius_m.is_finite() || *radius_m <= 0.0 {
                refs.out.push(CampaignValidationError::InvalidConfigValue {
                    field: "dialogue.actions.radius_m".to_string(),
                    reason: "RevealAreaMap radius_m must be > 0".to_string(),
                });
            }
        }
        _ => {}
    }
}

fn validate_party_refs(db: &ContentDatabase, rules: &RulesContent, out: &mut Findings) {
    let Some(party) = &db.party else { return };
    for member in &party.members {
        let mut refs = Refs {
            rules,
            db,
            kind: "party member",
            id: member.id.to_string(),
            out,
        };
        if let Some(class) = &member.class_id
            && rules.classes.get(class).is_none()
        {
            refs.push("class_id", "class", class);
        }
        if let Some(race) = &member.race_id
            && rules.races.get(race).is_none()
        {
            refs.push("race_id", "race", race);
        }
        for item in &member.starting_items {
            refs.item("starting_items", item);
        }
        for spell in &member.known_spells {
            refs.spell("known_spells", spell);
        }
    }
}

fn validate_classes_and_races(db: &ContentDatabase, rules: &RulesContent, out: &mut Findings) {
    for class in rules.classes.iter() {
        let mut refs = Refs {
            rules,
            db,
            kind: "class",
            id: class.id.to_string(),
            out,
        };
        for p in &class.proficiencies {
            if rules.proficiencies.get(p).is_none() {
                refs.push("proficiencies", "proficiency", p);
            }
        }
        for grant in &class.skill_grants {
            refs.skill("skill_grants", &grant.skill_id);
        }
        for item in &class.starting_items {
            refs.item("starting_items", item);
        }
    }
    for race in rules.races.iter() {
        let mut refs = Refs {
            rules,
            db,
            kind: "race",
            id: race.id.to_string(),
            out,
        };
        for p in &race.proficiencies {
            if rules.proficiencies.get(p).is_none() {
                refs.push("proficiencies", "proficiency", p);
            }
        }
        for grant in &race.skill_grants {
            refs.skill("skill_grants", &grant.skill_id);
        }
    }
}

fn validate_items(db: &ContentDatabase, rules: &RulesContent, out: &mut Findings) {
    for item in rules.items.iter() {
        {
            let mut refs = Refs {
                rules,
                db,
                kind: "item",
                id: item.id.to_string(),
                out,
            };
            if let Some(spell) = &item.spell_effect {
                refs.spell("spell_effect", spell);
            }
            if let Some(model) = &item.model_id {
                refs.model("model_id", model);
            }
            match &item.item_type {
                ItemType::Quest(data) => refs.quest("quest_id", &data.quest_id),
                ItemType::Consumable(data) => match &data.effect {
                    ConsumableEffect::CureCondition(c) => refs.condition("effect", c),
                    ConsumableEffect::CastSpell(s) | ConsumableEffect::LearnSpell(s) => {
                        refs.spell("effect", s);
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if let ItemType::Weapon(w) = &item.item_type {
            tactical(
                out,
                "item",
                &item.id,
                Some(w.reach_m),
                w.range_m,
                w.aoe_shape.as_ref(),
            );
        }
    }
}

fn validate_spells_and_monsters(db: &ContentDatabase, rules: &RulesContent, out: &mut Findings) {
    for spell in rules.spells.iter() {
        {
            let mut refs = Refs {
                rules,
                db,
                kind: "spell",
                id: spell.id.to_string(),
                out,
            };
            for effect in &spell.effects {
                match effect {
                    SpellEffect::ApplyCondition { condition_id, .. }
                    | SpellEffect::CureCondition(condition_id) => {
                        refs.condition("effects", condition_id);
                    }
                    _ => {}
                }
            }
        }
        tactical(
            out,
            "spell",
            &spell.id,
            None,
            Some(spell.range_m),
            spell.aoe_shape.as_ref(),
        );
    }
    for monster in rules.monsters.iter() {
        {
            let mut refs = Refs {
                rules,
                db,
                kind: "monster",
                id: monster.id.to_string(),
                out,
            };
            refs.model("model_id", &monster.model_id);
            for c in &monster.immune_conditions {
                refs.condition("immune_conditions", c);
            }
            for spell in &monster.spells {
                refs.spell("spells", &spell.spell_id);
            }
            for attack in &monster.attacks {
                if let Some(on_hit) = &attack.on_hit {
                    refs.condition("attacks.on_hit", &on_hit.condition_id);
                }
            }
            for entry in &monster.loot.items {
                refs.item("loot", &entry.item_id);
            }
        }
        for attack in &monster.attacks {
            let range = attack.ranged.then_some(attack.range_m);
            tactical(
                out,
                "monster",
                &monster.id,
                Some(attack.reach_m),
                range,
                attack.aoe_shape.as_ref(),
            );
        }
    }
}

fn validate_economy(db: &ContentDatabase, rules: &RulesContent, out: &mut Findings) {
    for npc in rules.npcs.iter() {
        let mut refs = Refs {
            rules,
            db,
            kind: "npc",
            id: npc.id.to_string(),
            out,
        };
        if let Some(model) = &npc.model_id {
            refs.model("model_id", model);
        }
        if let Some(dialogue) = &npc.dialogue_id
            && rules.dialogues.get(dialogue).is_none()
        {
            refs.push("dialogue_id", "dialogue", dialogue);
        }
        for quest in &npc.quest_ids {
            refs.quest("quest_ids", quest);
        }
        if let Some(template) = &npc.stock_template
            && rules.stock_templates.get(template).is_none()
        {
            refs.push("stock_template", "stock template", template);
        }
        for service in &npc.service_catalog.services {
            if let acrux_domain::npc::ServiceEffect::CureCondition(c) = &service.effect {
                refs.condition("service_catalog", c);
            }
        }
        if let Some(sw) = &npc.combat_switch {
            refs.monster("combat_switch.monster_id", &sw.monster_id);
            for support_id in &sw.support_monsters {
                refs.monster("combat_switch.support_monsters", support_id);
            }
        }
        if let Some(flag) = &npc.suppress_flag
            && flag.trim().is_empty()
        {
            out.push(CampaignValidationError::InvalidNpcCombatSwitch {
                npc_id: npc.id.clone(),
                reason: "suppress_flag must not be empty".to_string(),
            });
        }
        if let Some(sw) = &npc.combat_switch {
            if sw.support_monsters.len() > acrux_domain::npc::MAX_SUPPORT_MONSTERS {
                out.push(CampaignValidationError::InvalidNpcCombatSwitch {
                    npc_id: npc.id.clone(),
                    reason: format!(
                        "support_monsters has {} entries (max {})",
                        sw.support_monsters.len(),
                        acrux_domain::npc::MAX_SUPPORT_MONSTERS
                    ),
                });
            }
            if sw.trigger_flag.trim().is_empty() {
                out.push(CampaignValidationError::InvalidNpcCombatSwitch {
                    npc_id: npc.id.clone(),
                    reason: "trigger_flag must not be empty".to_string(),
                });
            }
            if sw
                .defeat_flag
                .as_deref()
                .is_some_and(|f| f.trim().is_empty())
            {
                out.push(CampaignValidationError::InvalidNpcCombatSwitch {
                    npc_id: npc.id.clone(),
                    reason: "defeat_flag must not be empty when set".to_string(),
                });
            }
            if sw.defeat_flag.as_deref() == Some(sw.trigger_flag.as_str()) {
                out.push(CampaignValidationError::InvalidNpcCombatSwitch {
                    npc_id: npc.id.clone(),
                    reason: "defeat_flag must differ from trigger_flag".to_string(),
                });
            }
            if let Some(dialogue_id) = &npc.dialogue_id
                && let Some(tree) = rules.dialogues.get(dialogue_id)
                && !sw.trigger_flag.trim().is_empty()
                && !dialogue_ops::dialogue_sets_flag(tree, &sw.trigger_flag, true)
            {
                out.push(CampaignValidationError::UntriggeredNpcCombatSwitch {
                    npc_id: npc.id.clone(),
                    dialogue_id: dialogue_id.clone(),
                    trigger_flag: sw.trigger_flag.clone(),
                });
            }
        }
        if let Some(dialogue_id) = &npc.dialogue_id
            && let Some(tree) = rules.dialogues.get(dialogue_id)
            && let ServiceDialogueStatus::MissingActions(missing) =
                dialogue_ops::service_dialogue_status(npc, std::slice::from_ref(tree))
        {
            let missing_services = missing
                .iter()
                .map(|kind| kind.label())
                .collect::<Vec<_>>()
                .join(", ");
            out.push(CampaignValidationError::MissingNpcServiceAction {
                npc_id: npc.id.clone(),
                dialogue_id: dialogue_id.clone(),
                missing_services,
            });
        }
    }
    for template in rules.stock_templates.iter() {
        let mut refs = Refs {
            rules,
            db,
            kind: "stock template",
            id: template.id.to_string(),
            out,
        };
        for entry in &template.entries {
            refs.item("entries", &entry.item_id);
        }
        for item in &template.magic_item_pool {
            refs.item("magic_item_pool", item);
        }
    }
}

fn validate_story(db: &ContentDatabase, rules: &RulesContent, out: &mut Findings) {
    for quest in rules.quests.iter() {
        let mut refs = Refs {
            rules,
            db,
            kind: "quest",
            id: quest.id.to_string(),
            out,
        };
        for required in &quest.required_quests {
            refs.quest("required_quests", required);
        }
        for stage in &quest.stages {
            for objective in &stage.objectives {
                match objective {
                    QuestObjective::KillMonsters { monster_id, .. } => {
                        refs.monster("objectives", monster_id);
                    }
                    QuestObjective::CollectItems { item_id, .. } => {
                        refs.item("objectives", item_id);
                    }
                    QuestObjective::ReachLocation { area_id, .. } => {
                        refs.area("objectives", area_id);
                    }
                    QuestObjective::TalkToNpc { npc_id } => refs.npc("objectives", npc_id),
                    QuestObjective::DeliverItem {
                        item_id, npc_id, ..
                    } => {
                        refs.item("objectives", item_id);
                        refs.npc("objectives", npc_id);
                    }
                    QuestObjective::EscortNpc {
                        npc_id, area_id, ..
                    } => {
                        refs.npc("objectives", npc_id);
                        refs.area("objectives", area_id);
                    }
                    QuestObjective::CustomFlag { .. } => {}
                }
            }
        }
        for reward in &quest.rewards {
            match reward {
                QuestReward::Item { item_id, .. } => refs.item("rewards", item_id),
                QuestReward::UnlockQuest(q) => refs.quest("rewards", q),
                _ => {}
            }
        }
    }
    for tree in rules.dialogues.iter() {
        let report = dialogue_ops::analyze_dialogue_graph(tree);
        if report.missing_root {
            out.push(CampaignValidationError::MissingDialogueRoot {
                dialogue_id: tree.id.clone(),
                root: tree.root,
            });
        }
        for broken in report.broken_targets {
            let slot = match broken.slot {
                TargetSlot::Choice => "choice",
                TargetSlot::CheckSuccess => "check.on_success",
                TargetSlot::CheckFailure => "check.on_failure",
            };
            out.push(CampaignValidationError::BrokenDialogueTarget {
                dialogue_id: tree.id.clone(),
                from_node: broken.from_node,
                target: broken.missing_target,
                slot,
            });
        }
        for node_id in report.unreachable {
            out.push(CampaignValidationError::UnreachableDialogueNode {
                dialogue_id: tree.id.clone(),
                node_id,
            });
        }

        let mut refs = Refs {
            rules,
            db,
            kind: "dialogue",
            id: tree.id.to_string(),
            out,
        };
        for node in tree.nodes.values() {
            node.conditions
                .iter()
                .for_each(|c| check_condition(&mut refs, c));
            node.actions.iter().for_each(|a| check_action(&mut refs, a));
            for choice in &node.choices {
                choice
                    .conditions
                    .iter()
                    .for_each(|c| check_condition(&mut refs, c));
                choice
                    .actions
                    .iter()
                    .for_each(|a| check_action(&mut refs, a));
                if let Some(check) = &choice.check {
                    if let CheckKind::Skill { skill_id } = &check.kind {
                        refs.skill("check", skill_id);
                    }
                    check
                        .success_actions
                        .iter()
                        .chain(&check.failure_actions)
                        .for_each(|a| check_action(&mut refs, a));
                }
            }
        }
    }
}

fn validate_actor_definitions(rules: &RulesContent, area: &AreaDefinition, out: &mut Findings) {
    for actor in &area.actors {
        let Some(definition) = &actor.definition_id else {
            continue;
        };
        let (kind, exists) = match actor.kind {
            ActorKind::Monster => ("monster", rules.monsters.get(definition).is_some()),
            ActorKind::Npc => ("npc", rules.npcs.get(definition).is_some()),
        };
        if !exists {
            out.push(CampaignValidationError::UnknownActorDefinition {
                area_id: area.id.clone(),
                actor_id: actor.id.clone(),
                kind,
                definition_id: definition.clone(),
            });
        }
    }
}

/// Validates every rules database against the others and against the areas.
pub(crate) fn validate_rules(db: &ContentDatabase) -> Findings {
    let rules = &db.rules;
    let mut out = Vec::new();
    validate_party_refs(db, rules, &mut out);
    validate_classes_and_races(db, rules, &mut out);
    validate_items(db, rules, &mut out);
    validate_spells_and_monsters(db, rules, &mut out);
    validate_economy(db, rules, &mut out);
    validate_story(db, rules, &mut out);
    crate::validation_builds::validate_feats(db, &mut out);
    crate::validation_companions::validate_companions(db, &mut out);
    for area in db.areas.values() {
        validate_actor_definitions(rules, area, &mut out);
    }
    out
}
