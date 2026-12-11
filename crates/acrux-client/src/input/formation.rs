// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Formation, grouping, and hold controls shared by keys and HUD clicks.

use crate::session::{ClientSettings, GameSession, SimCommand, key_code};
use acrux_domain::formation::PartyFollowMode;
use acrux_domain::types::EntityUid;
use acrux_protocol::GameCommand;
use acrux_sim::Simulation;
use bevy::prelude::*;

/// Switches to the next formation shape.
pub(crate) fn cycle_formation(simulation: &Simulation) -> GameCommand {
    GameCommand::SetFormation {
        formation: simulation.formation().next(),
    }
}

/// Companions follow together, or the lead walks alone.
pub(crate) fn toggle_group(simulation: &Simulation) -> GameCommand {
    let mode = if simulation.follow_mode() == PartyFollowMode::SoloLeader {
        PartyFollowMode::FollowAll
    } else {
        PartyFollowMode::SoloLeader
    };
    GameCommand::SetFollowMode { mode }
}

/// Every non-lead member and whether they are marked to hold.
fn companions(simulation: &Simulation) -> Vec<(EntityUid, bool)> {
    simulation.party().map_or_else(Vec::new, |party| {
        party
            .members()
            .iter()
            .filter(|m| m.uid != party.lead_member_uid())
            .map(|m| (m.uid, simulation.is_held(m.uid)))
            .collect()
    })
}

fn mark(entity_uid: EntityUid, hold: bool) -> GameCommand {
    GameCommand::SetMemberHold { entity_uid, hold }
}

const HOLD_SELECTED: GameCommand = GameCommand::SetFollowMode {
    mode: PartyFollowMode::HoldSelected,
};

/// Enters hold mode, marking every companion if none is marked, or leaves it.
fn hold_commands(mode: PartyFollowMode, companions: &[(EntityUid, bool)]) -> Vec<GameCommand> {
    if mode == PartyFollowMode::HoldSelected {
        return vec![GameCommand::SetFollowMode {
            mode: PartyFollowMode::FollowAll,
        }];
    }
    let mut commands = Vec::new();
    if !companions.iter().any(|&(_, held)| held) {
        commands.extend(companions.iter().map(|&(uid, _)| mark(uid, true)));
    }
    commands.push(HOLD_SELECTED);
    commands
}

/// Toggles one member's hold. Entering hold mode this way holds only them.
fn member_commands(
    mode: PartyFollowMode,
    companions: &[(EntityUid, bool)],
    target: EntityUid,
    target_held: bool,
) -> Vec<GameCommand> {
    if mode == PartyFollowMode::HoldSelected {
        return vec![mark(target, !target_held)];
    }
    let mut commands: Vec<GameCommand> = companions
        .iter()
        .filter(|&&(uid, held)| held && uid != target)
        .map(|&(uid, _)| mark(uid, false))
        .collect();
    commands.push(mark(target, true));
    commands.push(HOLD_SELECTED);
    commands
}

/// Commands of the hold key.
pub(crate) fn toggle_hold(simulation: &Simulation) -> Vec<GameCommand> {
    hold_commands(simulation.follow_mode(), &companions(simulation))
}

/// Commands of a Shift+click on a portrait.
pub(crate) fn toggle_member_hold(simulation: &Simulation, target: EntityUid) -> Vec<GameCommand> {
    member_commands(
        simulation.follow_mode(),
        &companions(simulation),
        target,
        simulation.is_held(target),
    )
}

/// Writes party commands from the formation, group, and hold keys.
pub(super) fn party_orders(
    keys: Res<ButtonInput<KeyCode>>,
    settings: Res<ClientSettings>,
    session: Res<GameSession>,
    mut commands_out: MessageWriter<SimCommand>,
) {
    let controls = &settings.0.controls;
    if keys.just_pressed(key_code(controls.keys.cycle_formation)) {
        commands_out.write(SimCommand(cycle_formation(&session.0)));
    }
    if keys.just_pressed(key_code(controls.keys.toggle_group)) {
        commands_out.write(SimCommand(toggle_group(&session.0)));
    }
    if keys.just_pressed(key_code(controls.keys.toggle_hold)) {
        commands_out.write_batch(toggle_hold(&session.0).into_iter().map(SimCommand));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hold_commands_mark_only_what_the_mode_needs() {
        let (a, b) = (EntityUid::new(), EntityUid::new());
        let leave = GameCommand::SetFollowMode {
            mode: PartyFollowMode::FollowAll,
        };
        use PartyFollowMode::{FollowAll, HoldSelected};
        let cases = [
            (
                "key, nothing marked",
                hold_commands(FollowAll, &[(a, false), (b, false)]),
                vec![mark(a, true), mark(b, true), HOLD_SELECTED],
            ),
            (
                "key, keeps marks",
                hold_commands(FollowAll, &[(a, true), (b, false)]),
                vec![HOLD_SELECTED],
            ),
            (
                "key, leaves hold",
                hold_commands(HoldSelected, &[(a, true)]),
                vec![leave],
            ),
            (
                "click, enters with only the target",
                member_commands(FollowAll, &[(a, true), (b, false)], b, false),
                vec![mark(a, false), mark(b, true), HOLD_SELECTED],
            ),
            (
                "click, releases in hold mode",
                member_commands(HoldSelected, &[(a, true)], a, true),
                vec![mark(a, false)],
            ),
        ];
        for (case, actual, expected) in cases {
            assert_eq!(actual, expected, "{case}");
        }
    }
}
