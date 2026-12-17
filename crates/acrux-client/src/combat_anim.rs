// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! One-shot combat clips (attack, cast, hit, die) driven by combat events.
//!
//! While an avatar carries a [`CombatPose`], gait syncing leaves it alone.

use std::collections::HashMap;

use acrux_domain::interaction::InteractableKind;
use acrux_domain::models::AnimationAction;
use acrux_domain::types::EntityUid;
use acrux_protocol::GameEvent;
use acrux_protocol::combat::{CombatEvent, EffectResult};
use bevy::prelude::*;

use crate::gltf_avatar::AvatarAnimationState;
use crate::session::{GameSession, InteractableEntity, PartyAvatar, SimEvent};

const POSE_BLEND_SECS: f32 = 0.1;

/// A one-shot combat clip that is still playing.
#[derive(Component, Debug, Clone, Copy)]
pub(crate) struct CombatPose {
    action: AnimationAction,
    remaining_secs: f32,
}

/// How long `action` holds the avatar.
const fn pose_secs(action: AnimationAction) -> f32 {
    match action {
        AnimationAction::Die => 1.6,
        AnimationAction::Hit => 0.5,
        _ => 0.9,
    }
}

/// Dying beats acting, and acting beats flinching.
const fn priority(action: AnimationAction) -> u8 {
    match action {
        AnimationAction::Die => 2,
        AnimationAction::Hit => 0,
        _ => 1,
    }
}

/// The clips `event` starts, per actor.
fn poses_for(event: &CombatEvent) -> Vec<(EntityUid, AnimationAction)> {
    match event {
        CombatEvent::AttackResolved {
            attacker,
            target,
            damage,
            ranged,
            ..
        } => {
            let attack = if *ranged {
                AnimationAction::AttackRanged
            } else {
                AnimationAction::AttackMelee
            };
            let mut poses = vec![(*attacker, attack)];
            if *damage > 0 {
                poses.push((*target, AnimationAction::Hit));
            }
            poses
        }
        CombatEvent::SpellCast {
            caster, results, ..
        } => std::iter::once((*caster, AnimationAction::Cast))
            .chain(
                results
                    .iter()
                    .filter(|(_, effects)| {
                        effects.iter().any(|e| matches!(e, EffectResult::Damage(_)))
                    })
                    .map(|(uid, _)| (*uid, AnimationAction::Hit)),
            )
            .collect(),
        CombatEvent::OverTime { uid, damage, .. } if *damage > 0 => {
            vec![(*uid, AnimationAction::Hit)]
        }
        CombatEvent::ActorDied { uid } => vec![(*uid, AnimationAction::Die)],
        _ => Vec::new(),
    }
}

/// Starts a pose on every avatar the latest combat events involve.
#[allow(clippy::type_complexity)]
pub(crate) fn start_combat_poses(
    mut commands: Commands,
    mut events: MessageReader<SimEvent>,
    mut avatars: Query<(
        Entity,
        Option<&PartyAvatar>,
        Option<&InteractableEntity>,
        Option<&CombatPose>,
        &mut AvatarAnimationState,
    )>,
) {
    let mut wanted: HashMap<EntityUid, AnimationAction> = HashMap::new();
    for event in events.read() {
        let GameEvent::Combat(combat) = &event.0 else {
            continue;
        };
        for (uid, action) in poses_for(combat) {
            let held = wanted.entry(uid).or_insert(action);
            if priority(action) >= priority(*held) {
                *held = action;
            }
        }
    }
    if wanted.is_empty() {
        return;
    }
    for (entity, member, actor, pose, mut animation) in &mut avatars {
        let Some(uid) = member.map(|m| m.uid).or_else(|| actor.map(|a| a.uid)) else {
            continue;
        };
        let Some(&action) = wanted.get(&uid) else {
            continue;
        };
        if pose.is_some_and(|p| priority(p.action) > priority(action)) {
            continue;
        }
        animation.request(action, POSE_BLEND_SECS);
        // Replays the clip when the same action happens twice in a row.
        animation.active = None;
        animation.playback_rate = 1.0;
        commands.entity(entity).insert(CombatPose {
            action,
            remaining_secs: pose_secs(action),
        });
    }
}

/// How fast a body that was already lying when the area loaded plays its
/// death clip, so it is down on its first frames rather than falling again.
const SETTLE_RATE: f32 = 30.0;

/// Lays a body down that has no pose yet, such as one remembered from an
/// earlier visit. It plays the death clip and holds its last frame.
#[allow(clippy::type_complexity)]
pub(crate) fn lay_down_bodies(
    mut commands: Commands,
    mut bodies: Query<
        (Entity, &InteractableEntity, &mut AvatarAnimationState),
        Without<CombatPose>,
    >,
) {
    for (entity, visual, mut animation) in &mut bodies {
        if visual.kind != InteractableKind::Body {
            continue;
        }
        animation.request(AnimationAction::Die, POSE_BLEND_SECS);
        animation.active = None;
        animation.playback_rate = SETTLE_RATE;
        commands.entity(entity).insert(CombatPose {
            action: AnimationAction::Die,
            remaining_secs: 0.0,
        });
    }
}

/// Counts poses down. The fallen stay down: a party member until healed, a
/// monster for good, as a body.
#[allow(clippy::type_complexity)]
pub(crate) fn expire_combat_poses(
    time: Res<Time>,
    session: Res<GameSession>,
    mut commands: Commands,
    mut posed: Query<(
        Entity,
        Option<&PartyAvatar>,
        Option<&InteractableEntity>,
        &mut CombatPose,
    )>,
) {
    for (entity, member, actor, mut pose) in &mut posed {
        pose.remaining_secs -= time.delta_secs();
        if pose.remaining_secs > 0.0 {
            continue;
        }
        let downed = pose.action == AnimationAction::Die
            && member
                .map(|m| m.uid)
                .or_else(|| actor.map(|a| a.uid))
                .is_some_and(|uid| session.0.is_down(uid));
        if !downed {
            commands.entity(entity).remove::<CombatPose>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_poses_for_combat_events_picks_clips() {
        let (a, b) = (EntityUid::new(), EntityUid::new());
        let attack = |damage, ranged| CombatEvent::AttackResolved {
            attacker: a,
            target: b,
            weapon: "Bow".into(),
            natural: 12,
            total: 17,
            armor_class: 14,
            hit: damage > 0,
            critical: false,
            damage,
            cover_bonus: 0,
            elevation_bonus: 0,
            ranged,
        };
        let cases = [
            (attack(0, false), vec![(a, AnimationAction::AttackMelee)]),
            (
                attack(4, true),
                vec![
                    (a, AnimationAction::AttackRanged),
                    (b, AnimationAction::Hit),
                ],
            ),
            (
                CombatEvent::ActorDied { uid: b },
                vec![(b, AnimationAction::Die)],
            ),
        ];
        for (event, expected) in cases {
            assert_eq!(poses_for(&event), expected, "{event:?}");
        }
    }
}
