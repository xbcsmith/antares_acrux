// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Game-log lines for stronghold events.

use acrux_domain::rules::RulesContent;
use acrux_domain::stronghold::{AgentRef, StrongholdDefinition};
use acrux_domain::types::{ContentId, EntityUid};
use acrux_protocol::stronghold::{SiegeOutcome, StrongholdEvent};

/// Display name of an entry of the stronghold definition, else its id.
fn named(
    rules: &RulesContent,
    id: &ContentId,
    find: impl Fn(&StrongholdDefinition, &ContentId) -> Option<String>,
) -> String {
    rules
        .stronghold
        .as_ref()
        .and_then(|d| find(d, id))
        .unwrap_or_else(|| id.to_string())
}

/// The log line for a stronghold event.
///
/// `member_name` names a party or benched member by runtime identifier, and
/// `companion_name` a companion by character id.
///
/// # Examples
///
/// ```
/// use acrux_client::screens::describe_stronghold_event;
/// use acrux_domain::rules::RulesContent;
/// use acrux_protocol::stronghold::StrongholdEvent;
///
/// let event = StrongholdEvent::StashCollected { items: Vec::new() };
/// let line = describe_stronghold_event(
///     &event,
///     &|_| "Ada".to_string(),
///     &|id| id.to_string(),
///     &RulesContent::default(),
/// );
/// assert_eq!(line, "Collected 0 items from the stash.");
/// ```
#[must_use]
pub fn describe_stronghold_event(
    event: &StrongholdEvent,
    member_name: &dyn Fn(EntityUid) -> String,
    companion_name: &dyn Fn(&ContentId) -> String,
    rules: &RulesContent,
) -> String {
    let slot = |id: &ContentId| named(rules, id, |d, id| d.slot(id).map(|s| s.name.clone()));
    let specialist =
        |id: &ContentId| named(rules, id, |d, id| d.specialist(id).map(|s| s.name.clone()));
    let mission = |id: &ContentId| named(rules, id, |d, id| d.mission(id).map(|m| m.name.clone()));
    let recipe = |id: &ContentId| named(rules, id, |d, id| d.recipe(id).map(|r| r.name.clone()));
    let siege = |id: &ContentId| named(rules, id, |d, id| d.siege(id).map(|s| s.name.clone()));
    let agent = |agent: &AgentRef| match agent {
        AgentRef::Companion(id) => companion_name(id),
        AgentRef::Specialist(id) => specialist(id),
    };
    match event {
        StrongholdEvent::TreasuryChanged { treasury, .. } => {
            format!("The treasury holds {treasury} gold.")
        }
        StrongholdEvent::ConstructionStarted {
            slot_id,
            tier,
            complete_day,
        } => format!(
            "Work begins on the {} (tier {tier}), due day {complete_day}.",
            slot(slot_id)
        ),
        StrongholdEvent::ConstructionCompleted { slot_id, tier } => {
            format!("The {} reaches tier {tier}.", slot(slot_id))
        }
        StrongholdEvent::BuildingDamaged { slot_id, tier } => {
            format!("The {} is damaged, down to tier {tier}.", slot(slot_id))
        }
        StrongholdEvent::BenchChanged {
            member, benched, ..
        } => {
            let verb = if *benched {
                "stays at the keep"
            } else {
                "rejoins the party"
            };
            format!("{} {verb}.", member_name(*member))
        }
        StrongholdEvent::SpecialistHired { specialist_id } => {
            format!("{} enters your service.", specialist(specialist_id))
        }
        StrongholdEvent::SpecialistDismissed { specialist_id } => {
            format!("{} leaves your service.", specialist(specialist_id))
        }
        StrongholdEvent::RoleAssigned { role, agent: who } => match who {
            Some(who) => format!("{} is now {role:?}.", agent(who)),
            None => format!("The post of {role:?} is vacant."),
        },
        StrongholdEvent::StatsChanged { stats } => format!(
            "Keep: security {}, prestige {}, economy {}, research {}.",
            stats.security, stats.prestige, stats.economy, stats.research
        ),
        StrongholdEvent::DayProcessed {
            day,
            income,
            upkeep,
            in_arrears,
        } => {
            let arrears = if *in_arrears {
                " Upkeep is in arrears!"
            } else {
                ""
            };
            format!("Day {day} accounts: +{income} gold, -{upkeep} upkeep.{arrears}")
        }
        StrongholdEvent::MissionDispatched {
            mission_id,
            agent: who,
            return_day,
        } => format!(
            "{} leaves on {}, back on day {return_day}.",
            agent(who),
            mission(mission_id)
        ),
        StrongholdEvent::MissionResolved {
            mission_id,
            agent: who,
            success,
        } => {
            let result = if *success { "succeeded" } else { "failed" };
            format!("{} returns: {} {result}.", agent(who), mission(mission_id))
        }
        StrongholdEvent::ResearchQueued {
            recipe_id,
            complete_day,
        } => format!("Ordered {}, due day {complete_day}.", recipe(recipe_id)),
        StrongholdEvent::ResearchCompleted {
            recipe_id,
            quantity,
            ..
        } => format!(
            "{} is finished: {quantity} in the stash.",
            recipe(recipe_id)
        ),
        StrongholdEvent::StashCollected { items } => {
            format!("Collected {} items from the stash.", items.len())
        }
        StrongholdEvent::SiegeAnnounced {
            siege_id,
            deadline_day,
        } => format!(
            "{} approaches the keep (day {deadline_day})!",
            siege(siege_id)
        ),
        StrongholdEvent::SiegeStarted { siege_id, .. } => {
            format!("{} attacks the keep!", siege(siege_id))
        }
        StrongholdEvent::SiegeResolved {
            siege_id,
            outcome,
            gold_lost,
        } => match outcome {
            SiegeOutcome::Repelled => format!("{} is repelled.", siege(siege_id)),
            SiegeOutcome::Sacked => format!(
                "{} sacks the keep; {gold_lost} gold is lost.",
                siege(siege_id)
            ),
        },
    }
}
