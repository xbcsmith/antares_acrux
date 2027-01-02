// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Presentation of simulation walkers: ambient actor transforms, gait driven
//! animation, and the crowd agents shared by party members and actors.

use crate::area_loader::AreaActorEntity;
use crate::combat_anim::CombatPose;
use crate::gltf_avatar::AvatarAnimationState;
use crate::session::{ClientSettings, GameSession, InteractableEntity, PartyAvatar};
use acrux_domain::ai::AlertState;
use acrux_domain::models::AnimationAction;
use acrux_domain::types::EntityUid;
use acrux_nav::{CrowdAgent, Gait, locomotion_blend};
use acrux_sim::CrowdIntent;
use bevy::prelude::*;
use std::collections::HashMap;

/// How quickly walkers turn toward their simulated facing.
pub(crate) const TURN_SMOOTHING: f32 = 18.0;
const GAIT_BLEND_SECS: f32 = 0.2;

/// Animation an actor plays while unaware and standing still.
#[derive(Component, Debug, Clone, Copy)]
pub struct AuthoredIdle(pub AnimationAction);

/// Clip and playback rate for a character moving at `speed`, falling back to
/// `standing` when it is not really moving.
///
/// # Examples
///
/// ```
/// use acrux_client::actors::gait_animation;
/// use acrux_domain::models::AnimationAction;
///
/// let (action, rate) = gait_animation(0.0, 2.0, 4.5, AnimationAction::CombatIdle);
/// assert_eq!((action, rate), (AnimationAction::CombatIdle, 1.0));
/// ```
#[must_use]
pub fn gait_animation(
    speed: f32,
    walk_speed: f32,
    run_speed: f32,
    standing: AnimationAction,
) -> (AnimationAction, f32) {
    let blend = locomotion_blend(speed, walk_speed, run_speed);
    match blend.gait {
        Gait::Idle => (standing, 1.0),
        Gait::Walk => (AnimationAction::Walk, blend.playback_rate),
        Gait::Run => (AnimationAction::Run, blend.playback_rate),
    }
}

/// Requests `action` at `rate`, cross-fading only when the clip changes.
pub(crate) fn apply_animation(
    animation: &mut Mut<AvatarAnimationState>,
    (action, rate): (AnimationAction, f32),
) {
    if animation.desired != action {
        animation.request(action, GAIT_BLEND_SECS);
    }
    if (animation.playback_rate - rate).abs() > 0.01 {
        animation.playback_rate = rate;
    }
}

/// Moves ambient actors to their simulated pose and animates them.
#[allow(clippy::type_complexity)]
pub(crate) fn sync_actors(
    time: Res<Time>,
    session: Res<GameSession>,
    settings: Res<ClientSettings>,
    mut actors: Query<
        (
            &InteractableEntity,
            &AuthoredIdle,
            &mut Transform,
            &mut AvatarAnimationState,
            Has<CombatPose>,
        ),
        With<AreaActorEntity>,
    >,
) {
    let controls = &settings.0.controls;
    let blend = 1.0 - (-TURN_SMOOTHING * time.delta_secs()).exp();
    for (interactable, idle, mut transform, mut animation, posed) in &mut actors {
        let Some(state) = session.0.actor(interactable.uid) else {
            continue;
        };
        let position = Vec3::from_array(state.position.to_array());
        let rotation = transform
            .rotation
            .slerp(Quat::from_rotation_y(state.yaw_rad), blend);
        // Only write on change, so standing actors do not dirty transforms.
        if transform.translation != position || transform.rotation.angle_between(rotation) > 1e-3 {
            transform.translation = position;
            transform.rotation = rotation;
        }
        if posed {
            continue;
        }
        let in_combat =
            session.0.combat_active() && session.0.turn_resources(interactable.uid).is_some();
        let standing = if in_combat || state.alert == AlertState::Hostile {
            AnimationAction::CombatIdle
        } else {
            state.ambient.unwrap_or(idle.0)
        };
        apply_animation(
            &mut animation,
            gait_animation(
                state.speed_mps,
                controls.walk_speed_mps,
                controls.run_speed_mps,
                standing,
            ),
        );
    }
}

type Walkers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        Option<&'static PartyAvatar>,
        Option<&'static InteractableEntity>,
        &'static Transform,
        Option<&'static mut CrowdAgent>,
    ),
    Or<(With<PartyAvatar>, With<AreaActorEntity>)>,
>;

/// Mirrors every party member and actor into a [`CrowdAgent`], idle ones
/// included so that walkers steer around them.
///
/// Must run before transforms are synchronized: the distance still to be
/// applied is the walker's current velocity.
pub(crate) fn sync_crowd_agents(
    time: Res<Time>,
    session: Res<GameSession>,
    mut commands: Commands,
    mut walkers: Walkers,
) {
    let intents: HashMap<EntityUid, CrowdIntent> = session
        .0
        .crowd_agents()
        .into_iter()
        .map(|intent| (intent.uid, intent))
        .collect();
    let dt = time.delta_secs();
    for (entity, avatar, interactable, transform, agent) in &mut walkers {
        let Some(intent) = avatar
            .map(|a| a.uid)
            .or_else(|| interactable.map(|i| i.uid))
            .and_then(|uid| intents.get(&uid))
        else {
            continue;
        };
        let velocity = if dt > 0.0 {
            (Vec3::from_array(intent.position.to_array()) - transform.translation) / dt
        } else {
            Vec3::ZERO
        };
        let updated = CrowdAgent {
            uid: intent.uid,
            desired_speed: intent.speed_mps,
            max_speed: intent.speed_mps,
            target: intent.goal.map(|g| Vec3::from_array(g.to_array())),
            velocity,
        };
        match agent {
            Some(mut agent) => {
                agent.set_if_neq(updated);
            }
            None => {
                commands.entity(entity).insert(updated);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_gait_animation_follows_actual_speed() {
        let cases = [
            (0.0, AnimationAction::Interact),
            (2.0, AnimationAction::Walk),
            (4.5, AnimationAction::Run),
        ];
        for (speed, expected) in cases {
            let (action, rate) = gait_animation(speed, 2.0, 4.5, AnimationAction::Interact);
            assert_eq!(action, expected, "speed {speed}");
            assert!((rate - 1.0).abs() < 1e-5, "speed {speed}: rate {rate}");
        }
    }
}
