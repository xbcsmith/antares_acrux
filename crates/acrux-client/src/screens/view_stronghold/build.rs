// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Reads the simulation into the stronghold screen's rows.
//!
//! Every gate mirrors a rule the simulation enforces, so a button is greyed
//! out with the same reason a refused command would report.

use super::{
    AgentChoice, BenchRow, BuildingRow, ConstructionProgress, LedgerRow, MissionRow, NextTierRow,
    PartyRow, QueueRow, RecipeRow, RoleRow, SiegeStatus, SpecialistRow, StrongholdView,
};
use acrux_domain::party::{Character, MAX_PARTY_SIZE};
use acrux_domain::stronghold::{
    AgentRef, MINUTES_PER_DAY, StaffRole, StrongholdDefinition, StrongholdPrerequisite,
    StrongholdState, total_minutes,
};
use acrux_domain::types::ContentId;
use acrux_sim::Simulation;
use std::collections::BTreeMap;

fn days_left(complete_at: u64, now: u64) -> u32 {
    u32::try_from(complete_at.saturating_sub(now).div_ceil(MINUTES_PER_DAY)).unwrap_or(u32::MAX)
}

fn cost_text(gold: u32, resources: &BTreeMap<ContentId, u32>) -> String {
    std::iter::once(format!("{gold} gold"))
        .chain(resources.iter().map(|(id, n)| format!("{n} {id}")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Read access shared by the row builders.
struct Keep<'a> {
    sim: &'a Simulation,
    def: &'a StrongholdDefinition,
    state: &'a StrongholdState,
    now: u64,
}

impl Keep<'_> {
    fn quest_done(&self, id: &ContentId) -> bool {
        self.sim.quest_log().is_completed(id)
    }

    fn unmet(&self, prerequisites: &[StrongholdPrerequisite]) -> Result<(), String> {
        self.state
            .unmet(prerequisites, &|q| self.quest_done(q), &|f| {
                self.sim.flags().get(f)
            })
            .map_or(Ok(()), |missing| Err(format!("Requires {missing}")))
    }

    fn funds(&self, gold: u32, resources: &BTreeMap<ContentId, u32>) -> Result<(), String> {
        self.state
            .can_afford(gold, resources)
            .map_err(|e| e.to_string())
    }

    fn agents(&self, role: StaffRole, only_free: bool) -> Vec<AgentChoice> {
        let companions = self
            .state
            .bench
            .iter()
            .map(|c| AgentRef::Companion(c.id.clone()));
        let hired = self
            .state
            .specialists
            .iter()
            .map(|id| AgentRef::Specialist(id.clone()));
        companions
            .chain(hired)
            .filter(|a| !only_free || !self.state.on_mission(a))
            .map(|agent| AgentChoice {
                name: self.state.agent_name(self.def, &agent),
                rating: self.state.rating(
                    self.def,
                    &agent,
                    role,
                    &self.sim.rules().levels.system.modifier,
                ),
                agent,
            })
            .collect()
    }

    fn building(&self, index: usize) -> BuildingRow {
        let slot = &self.def.building_slots[index];
        let tier = self.state.tier(&slot.id);
        let standing = slot
            .tier(tier)
            .map_or_else(|| "Ruins".to_string(), |t| t.name.clone());
        let next = slot.tier(tier + 1).map(|t| NextTierRow {
            name: t.name.clone(),
            cost: cost_text(t.gold_cost, &t.resource_cost),
            days: t.build_days,
            prerequisites: t
                .prerequisites
                .iter()
                .map(|p| {
                    let met = self.unmet(std::slice::from_ref(p)).is_ok();
                    let text = match p {
                        StrongholdPrerequisite::Quest(id) => format!("Quest {id}"),
                        StrongholdPrerequisite::Flag(flag) => format!("Flag {flag}"),
                        StrongholdPrerequisite::Building { slot, tier } => {
                            let name = self.def.slot(slot).map_or(slot.as_str(), |s| &s.name);
                            format!("{name} tier {tier}")
                        }
                    };
                    (text, met)
                })
                .collect(),
        });
        let progress = self
            .state
            .projects
            .iter()
            .find(|p| p.slot == slot.id)
            .map(|p| {
                let total = slot
                    .tier(p.tier)
                    .map_or(1, |t| u64::from(t.build_days) * MINUTES_PER_DAY)
                    .max(1);
                let left = p.complete_at.saturating_sub(self.now).min(total);
                ConstructionProgress {
                    fraction: 1.0 - left as f32 / total as f32,
                    days_left: days_left(p.complete_at, self.now),
                }
            });
        let upgrade = self
            .state
            .check_upgrade(self.def, &slot.id, &|q| self.quest_done(q), &|f| {
                self.sim.flags().get(f)
            })
            .map(|_| ())
            .map_err(|e| e.to_string());
        BuildingRow {
            slot_id: slot.id.clone(),
            name: slot.name.clone(),
            tier,
            max_tier: u32::try_from(slot.tiers.len()).unwrap_or(u32::MAX),
            standing,
            next,
            upgrade,
            progress,
        }
    }

    fn specialists(&self) -> Vec<SpecialistRow> {
        self.def
            .specialists
            .iter()
            .map(|s| {
                let hired = self.state.specialists.contains(&s.id);
                let gate = if !hired {
                    self.unmet(&s.prerequisites)
                        .and_then(|()| self.funds(s.hire_cost, &BTreeMap::new()))
                } else if self.state.on_mission(&AgentRef::Specialist(s.id.clone())) {
                    Err("Away on a mission".to_string())
                } else {
                    Ok(())
                };
                SpecialistRow {
                    id: s.id.clone(),
                    name: s.name.clone(),
                    role: s.role,
                    rating: s.rating,
                    hire_cost: s.hire_cost,
                    upkeep: s.upkeep_per_day,
                    hired,
                    gate,
                }
            })
            .collect()
    }

    fn at_keep(&self) -> Result<(), String> {
        if self.sim.at_stronghold() {
            Ok(())
        } else {
            Err("The party must be at the stronghold".to_string())
        }
    }

    fn party(&self, members: &[Character]) -> Vec<PartyRow> {
        members
            .iter()
            .map(|m| PartyRow {
                uid: m.uid,
                name: m.name.clone(),
                gate: self.at_keep().and_then(|()| {
                    if members.len() > 1 {
                        Ok(())
                    } else {
                        Err("Someone must travel".to_string())
                    }
                }),
            })
            .collect()
    }

    fn bench(&self, party_size: usize) -> Vec<BenchRow> {
        self.state
            .bench
            .iter()
            .map(|c| {
                let away = self.state.on_mission(&AgentRef::Companion(c.id.clone()));
                let gate = self.at_keep().and_then(|()| {
                    if away {
                        Err("Away on a mission".to_string())
                    } else if party_size >= MAX_PARTY_SIZE {
                        Err("The party is full".to_string())
                    } else {
                        Ok(())
                    }
                });
                BenchRow {
                    character_id: c.id.clone(),
                    name: c.name.clone(),
                    away,
                    gate,
                }
            })
            .collect()
    }

    fn missions(&self) -> Vec<MissionRow> {
        self.def
            .missions
            .iter()
            .map(|m| {
                let active = self
                    .state
                    .missions
                    .iter()
                    .find(|a| a.mission_id == m.id)
                    .map(|a| {
                        (
                            self.state.agent_name(self.def, &a.agent),
                            days_left(a.complete_at, self.now),
                        )
                    });
                let candidates = self.agents(m.role, true);
                let gate = if active.is_some() {
                    Err("Already under way".to_string())
                } else if !m.repeatable && self.state.completed_missions.contains(&m.id) {
                    Err("Already completed".to_string())
                } else {
                    self.unmet(&m.prerequisites)
                        .and_then(|()| self.funds(m.gold_cost, &BTreeMap::new()))
                        .and_then(|()| {
                            if candidates.is_empty() {
                                Err("Nobody is free to go".to_string())
                            } else {
                                Ok(())
                            }
                        })
                };
                MissionRow {
                    id: m.id.clone(),
                    name: m.name.clone(),
                    description: m.description.clone(),
                    terms: format!(
                        "{} days, {} gold, {:?} difficulty {}",
                        m.days, m.gold_cost, m.role, m.difficulty
                    ),
                    active,
                    gate,
                    candidates,
                }
            })
            .collect()
    }

    fn recipes(&self, research: i32) -> Vec<RecipeRow> {
        self.def
            .recipes
            .iter()
            .map(|r| {
                let gate = if research < r.min_research {
                    Err(format!("Needs research {}", r.min_research))
                } else {
                    self.unmet(&r.prerequisites)
                        .and_then(|()| self.funds(r.gold_cost, &r.resource_cost))
                };
                RecipeRow {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    terms: format!(
                        "{}, {} days, research {}",
                        cost_text(r.gold_cost, &r.resource_cost),
                        r.days,
                        r.min_research
                    ),
                    gate,
                }
            })
            .collect()
    }
}

/// Builds the screen from the simulation; `None` without a stronghold.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::stronghold_view;
/// use acrux_sim::Simulation;
///
/// assert!(stronghold_view(&Simulation::new(1)).is_none());
/// ```
#[must_use]
pub fn stronghold_view(sim: &Simulation) -> Option<StrongholdView> {
    let def = sim.stronghold_definition()?;
    let state = sim.stronghold()?;
    let party = sim.party()?;
    let keep = Keep {
        sim,
        def,
        state,
        now: total_minutes(sim.time),
    };
    let stats = sim.stronghold_stats();
    let item_name = |id: &ContentId| {
        sim.rules()
            .items
            .get(id)
            .map_or_else(|| id.to_string(), |i| i.name.clone())
    };
    let mut stash: BTreeMap<String, usize> = BTreeMap::new();
    for item in &state.stash {
        *stash.entry(item_name(item)).or_default() += 1;
    }
    Some(StrongholdView {
        name: def.name.clone(),
        at_keep: sim.at_stronghold(),
        day: sim.time.day,
        treasury: state.treasury,
        party_gold: party.gold,
        resources: state
            .resources
            .iter()
            .map(|(id, n)| (id.to_string(), *n))
            .collect(),
        stats,
        income: state.daily_income(
            def,
            sim.time.day.saturating_add(1),
            &sim.rules().levels.system.modifier,
        ),
        upkeep: state.daily_upkeep(def),
        in_arrears: state.in_arrears,
        buildings: (0..def.building_slots.len())
            .map(|i| keep.building(i))
            .collect(),
        roles: StaffRole::ALL
            .into_iter()
            .map(|role| RoleRow {
                role,
                holder: state
                    .assignments
                    .get(&role)
                    .map(|a| state.agent_name(def, a)),
                candidates: keep.agents(role, false),
            })
            .collect(),
        specialists: keep.specialists(),
        party: keep.party(party.members()),
        bench: keep.bench(party.members().len()),
        missions: keep.missions(),
        recipes: keep.recipes(stats.research),
        queue: state
            .research
            .iter()
            .map(|order| QueueRow {
                name: def
                    .recipe(&order.recipe_id)
                    .map_or_else(|| order.recipe_id.to_string(), |r| r.name.clone()),
                days_left: days_left(order.complete_at, keep.now),
            })
            .collect(),
        collect: if state.stash.is_empty() {
            Err("The stash is empty".to_string())
        } else {
            Ok(())
        },
        stash: stash.into_iter().collect(),
        siege: state.siege.as_ref().map(|s| SiegeStatus {
            name: def
                .siege(&s.siege_id)
                .map_or_else(|| s.siege_id.to_string(), |d| d.name.clone()),
            deadline_day: s.deadline_day,
            engaged: s.engaged,
        }),
        ledger: state
            .ledger
            .iter()
            .rev()
            .map(|e| LedgerRow {
                day: e.day,
                description: e.description.clone(),
                gold_delta: e.gold_delta,
            })
            .collect(),
    })
}

#[cfg(test)]
#[allow(clippy::expect_used)] // Tests read checked-in fixtures; a failure is the assertion.
mod tests {
    use super::*;
    use crate::screens::test_support::{rules, test_party_definition};
    use acrux_domain::types::WorldPos;
    use acrux_protocol::GameCommand;
    use acrux_protocol::stronghold::StrongholdCommand;
    use acrux_sim::FlatGround;

    fn sim() -> Simulation {
        let mut sim = Simulation::new(7);
        sim.set_rules(rules());
        sim.spawn_party(&test_party_definition(), WorldPos::ZERO, 0.0, &FlatGround)
            .expect("party spawns");
        sim
    }

    fn id(text: &str) -> ContentId {
        ContentId::new(text).expect("slug")
    }

    #[test]
    fn test_stronghold_view_gates_follow_place_funds_and_progress() {
        let mut sim = sim();
        let view = stronghold_view(&sim).expect("test campaign has a keep");
        // Away from the hub nobody can be benched, but building is fine.
        assert!(view.party.iter().all(|p| p.gate.is_err()));
        let gate = |v: &StrongholdView| {
            v.buildings
                .iter()
                .find(|b| b.slot_id == id("gatehouse"))
                .cloned()
                .expect("gatehouse")
        };
        assert_eq!((gate(&view).tier, gate(&view).upgrade), (0, Ok(())));

        sim.step(GameCommand::LoadArea {
            area_id: id("outdoor_meadow"),
        });
        sim.step(GameCommand::Stronghold(StrongholdCommand::StartUpgrade {
            slot_id: id("gatehouse"),
        }));
        let view = stronghold_view(&sim).expect("keep");
        assert!(view.party.iter().all(|p| p.gate.is_ok()));
        assert_eq!(view.treasury, 200);
        let building = gate(&view);
        assert!(building.upgrade.is_err(), "already under way");
        assert_eq!(building.progress.map(|p| p.days_left), Some(2));
        assert_eq!(view.ledger.first().map(|l| l.gold_delta), Some(-100));
    }
}
