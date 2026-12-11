// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Shows the party's `Light` spell as a lamp carried by the lead.

use crate::session::{AcruxSet, GameSession, PartyAvatar};
use acrux_domain::conditions::BuffKind;
use bevy::prelude::*;

/// Height of the lamp above the lead's feet.
const LAMP_HEIGHT_M: f32 = 2.4;
/// Brightness added per point of buff magnitude.
const LUMENS_PER_MAGNITUDE: f32 = 40_000.0;
/// Reach of the lamp before the magnitude is added.
const BASE_RANGE_M: f32 = 8.0;
/// Reach added per point of buff magnitude.
const RANGE_PER_MAGNITUDE_M: f32 = 2.0;

/// Marker on the lamp spawned for the `Light` buff.
#[derive(Component, Debug)]
struct BuffLamp;

/// Keeps exactly one lamp on the lead while the `Light` buff runs.
fn sync_light_buff(
    mut commands: Commands,
    session: Res<GameSession>,
    avatars: Query<(Entity, &PartyAvatar)>,
    lamps: Query<(Entity, &ChildOf), With<BuffLamp>>,
) {
    let magnitude = session.0.active_spells().magnitude(BuffKind::Light);
    let lead = session.0.party().map(|p| p.lead_member_uid());
    let bearer = avatars
        .iter()
        .find(|(_, avatar)| magnitude > 0 && Some(avatar.uid) == lead)
        .map(|(entity, _)| entity);
    let mut lit = false;
    for (lamp, parent) in &lamps {
        if Some(parent.parent()) == bearer && !lit {
            lit = true;
        } else {
            commands.entity(lamp).despawn();
        }
    }
    if let Some(bearer) = bearer.filter(|_| !lit) {
        let strength = f32::from(magnitude);
        commands.entity(bearer).with_child((
            BuffLamp,
            PointLight {
                intensity: LUMENS_PER_MAGNITUDE * strength,
                range: BASE_RANGE_M + RANGE_PER_MAGNITUDE_M * strength,
                ..default()
            },
            Transform::from_xyz(0.0, LAMP_HEIGHT_M, 0.0),
        ));
    }
}

/// Registers the lamp after the party has been synchronized.
pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Update, sync_light_buff.in_set(AcruxSet::Present));
}
