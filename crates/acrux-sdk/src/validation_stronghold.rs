// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Validation of the stronghold definition: hub area, models, items, monsters,
//! prerequisites, resource sources, and building pad placement.

use crate::database::ContentDatabase;
use crate::validation_builds::unknown_ref;
use crate::validation_error::CampaignValidationError;
use acrux_domain::areas::AreaGenerator;
use acrux_domain::stronghold::{StrongholdDefinition, StrongholdPrerequisite};
use acrux_domain::types::ContentId;
use std::collections::BTreeSet;

type Findings = Vec<CampaignValidationError>;

/// Validates the campaign's stronghold, if it has one.
pub(crate) fn validate_stronghold(db: &ContentDatabase) -> Findings {
    let mut out = Findings::new();
    let Some(keep) = &db.rules.stronghold else {
        return out;
    };
    check_hub(db, keep, &mut out);
    check_content(db, keep, &mut out);
    check_prerequisites(db, keep, &mut out);
    check_buildable_tiers(keep, &mut out);
    check_resources(keep, &mut out);
    check_pads(keep, &mut out);
    out
}

fn check_hub(db: &ContentDatabase, keep: &StrongholdDefinition, out: &mut Findings) {
    match db.area(&keep.hub_area).map(|area| &area.generator) {
        None => unknown_ref(
            out,
            "stronghold",
            &keep.id,
            "hub_area",
            "area",
            &keep.hub_area,
        ),
        Some(AreaGenerator::DungeonWfc(_)) => {
            out.push(CampaignValidationError::StrongholdHubNotOutdoor {
                stronghold_id: keep.id.clone(),
                area_id: keep.hub_area.clone(),
            });
        }
        Some(AreaGenerator::Outdoor(_)) => {}
    }
}

/// Models of building stages, items handed out, and siege monsters.
fn check_content(db: &ContentDatabase, keep: &StrongholdDefinition, out: &mut Findings) {
    for slot in &keep.building_slots {
        let ruined = ("ruined_model_id", &slot.ruined_model_id);
        let stages = slot.tiers.iter().map(|t| ("tiers", &t.model_id));
        for (field, model) in std::iter::once(ruined).chain(stages) {
            if !db.models.contains(model) {
                unknown_ref(out, "building slot", &slot.id, field, "model", model);
            }
        }
    }

    let recipes = keep
        .recipes
        .iter()
        .map(|r| ("recipe", &r.id, "item_id", &r.item_id));
    let mission_rewards = keep.missions.iter().flat_map(|m| {
        m.rewards
            .items
            .iter()
            .map(|item| ("mission", &m.id, "rewards", item))
    });
    let siege_rewards = keep.sieges.iter().flat_map(|s| {
        s.rewards
            .items
            .iter()
            .map(|item| ("siege", &s.id, "rewards", item))
    });
    for (kind, id, field, item) in recipes.chain(mission_rewards).chain(siege_rewards) {
        if db.rules.items.get(item).is_none() {
            unknown_ref(out, kind, id, field, "item", item);
        }
    }

    for siege in &keep.sieges {
        for attacker in &siege.attackers {
            let monster = &attacker.monster_id;
            if db.rules.monsters.get(monster).is_none() {
                unknown_ref(out, "siege", &siege.id, "attackers", "monster", monster);
            }
        }
    }
}

/// Every prerequisite list with the kind and identifier of its owner.
fn prerequisite_lists(
    keep: &StrongholdDefinition,
) -> impl Iterator<Item = (&'static str, &ContentId, &[StrongholdPrerequisite])> {
    let tiers = keep.building_slots.iter().flat_map(|s| {
        s.tiers
            .iter()
            .map(|t| ("building slot", &s.id, t.prerequisites.as_slice()))
    });
    let specialists = keep
        .specialists
        .iter()
        .map(|s| ("specialist", &s.id, s.prerequisites.as_slice()));
    let missions = keep
        .missions
        .iter()
        .map(|m| ("mission", &m.id, m.prerequisites.as_slice()));
    let recipes = keep
        .recipes
        .iter()
        .map(|r| ("recipe", &r.id, r.prerequisites.as_slice()));
    let sieges = keep
        .sieges
        .iter()
        .map(|s| ("siege", &s.id, s.prerequisites.as_slice()));
    tiers
        .chain(specialists)
        .chain(missions)
        .chain(recipes)
        .chain(sieges)
}

/// Whether `slot` exists and has a tier numbered `tier`.
fn has_tier(keep: &StrongholdDefinition, slot: &ContentId, tier: u32) -> bool {
    keep.slot(slot).is_some_and(|s| s.tier(tier).is_some())
}

/// Quest, building slot, and tier references of every prerequisite.
fn check_prerequisites(db: &ContentDatabase, keep: &StrongholdDefinition, out: &mut Findings) {
    for (kind, id, list) in prerequisite_lists(keep) {
        for prerequisite in list {
            match prerequisite {
                StrongholdPrerequisite::Quest(quest) if db.rules.quests.get(quest).is_none() => {
                    unknown_ref(out, kind, id, "prerequisites", "quest", quest);
                }
                StrongholdPrerequisite::Building { slot, .. } if keep.slot(slot).is_none() => {
                    unknown_ref(out, kind, id, "prerequisites", "building slot", slot);
                }
                StrongholdPrerequisite::Building { slot, tier } if !has_tier(keep, slot, *tier) => {
                    out.push(CampaignValidationError::InvalidStrongholdPrerequisite {
                        owner: format!("{kind} '{id}'"),
                        reason: format!("building '{slot}' has no tier {tier}"),
                    });
                }
                _ => {}
            }
        }
    }
}

/// Reports tiers that can never be built because their building prerequisites
/// need the tier itself, directly or through other slots.
fn check_buildable_tiers(keep: &StrongholdDefinition, out: &mut Findings) {
    // Raise every slot as far as it will go until nothing changes.
    let mut built: BTreeSet<(&ContentId, u32)> = BTreeSet::new();
    loop {
        let before = built.len();
        for slot in &keep.building_slots {
            for (number, tier) in (1u32..).zip(&slot.tiers) {
                // Bad references are reported on their own, so they pass here.
                let met = tier.prerequisites.iter().all(|p| match p {
                    StrongholdPrerequisite::Building { slot, tier } => {
                        !has_tier(keep, slot, *tier) || built.contains(&(slot, *tier))
                    }
                    _ => true,
                });
                if !met {
                    break;
                }
                built.insert((&slot.id, number));
            }
        }
        if built.len() == before {
            break;
        }
    }
    for slot in &keep.building_slots {
        let stuck = (1u32..)
            .zip(&slot.tiers)
            .find(|(number, _)| !built.contains(&(&slot.id, *number)));
        if let Some((number, _)) = stuck {
            out.push(CampaignValidationError::InvalidStrongholdPrerequisite {
                owner: format!("building slot '{}'", slot.id),
                reason: format!("tier {number} depends on itself or on an unbuildable tier"),
            });
        }
    }
}

/// Warns once per resource that is spent but has no source.
fn check_resources(keep: &StrongholdDefinition, out: &mut Findings) {
    let sources: BTreeSet<&ContentId> = [&keep.starting_resources, &keep.economy.daily_resources]
        .into_iter()
        .chain(
            keep.building_slots
                .iter()
                .flat_map(|s| s.tiers.iter().map(|t| &t.bonuses.daily_resources)),
        )
        .chain(keep.missions.iter().map(|m| &m.rewards.resources))
        .chain(keep.sieges.iter().map(|s| &s.rewards.resources))
        .flat_map(|map| map.iter().filter(|(_, n)| **n > 0).map(|(id, _)| id))
        .collect();
    let spent: BTreeSet<&ContentId> = keep
        .building_slots
        .iter()
        .flat_map(|s| s.tiers.iter().map(|t| &t.resource_cost))
        .chain(keep.recipes.iter().map(|r| &r.resource_cost))
        .flat_map(|map| map.iter().filter(|(_, n)| **n > 0).map(|(id, _)| id))
        .collect();
    out.extend(spent.difference(&sources).map(|id| {
        CampaignValidationError::UnobtainableStrongholdResource {
            resource_id: (*id).clone(),
        }
    }));
}

fn check_pads(keep: &StrongholdDefinition, out: &mut Findings) {
    for (index, first) in keep.building_slots.iter().enumerate() {
        for second in &keep.building_slots[index + 1..] {
            let reach = first.pad_radius_m + second.pad_radius_m;
            if first.position.distance_xz(second.position) < reach {
                out.push(CampaignValidationError::OverlappingBuildingPads {
                    first: first.id.clone(),
                    second: second.id.clone(),
                });
            }
        }
    }
}
