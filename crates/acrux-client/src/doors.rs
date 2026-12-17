// SPDX-FileCopyrightText: 2026 Brett Smith <xbcsmith@gmail.com>
// SPDX-License-Identifier: Apache-2.0

//! Door presentation: swinging the panel and removing it from collision,
//! sight lines, and the navigation mesh while open.

use crate::session::{InteractableEntity, SimEvent};
use acrux_nav::ExcludeColliderFromNavmesh;
use acrux_protocol::GameEvent;
use avian3d::prelude::ColliderDisabled;
use bevy::prelude::*;
use std::f32::consts::FRAC_PI_2;

/// A door and where its panel rests when closed.
#[derive(Component, Debug, Clone, Copy)]
pub struct DoorPanel {
    /// Authored transform of the closed door.
    pub closed: Transform,
}

/// Transform of a door swung a quarter turn about its left edge.
///
/// # Examples
///
/// ```
/// use acrux_client::doors::open_transform;
/// use bevy::prelude::{Transform, Vec3};
///
/// let open = open_transform(Transform::IDENTITY, 1.0);
/// // The hinge edge stays where it was.
/// assert!(open.transform_point(Vec3::NEG_X).distance(Vec3::NEG_X) < 1e-5);
/// ```
#[must_use]
pub fn open_transform(closed: Transform, half_width: f32) -> Transform {
    let hinge = Vec3::new(-half_width, 0.0, 0.0);
    let swing = Quat::from_rotation_y(FRAC_PI_2);
    closed * Transform::from_translation(hinge - swing * hinge).with_rotation(swing)
}

/// Poses a door and switches its collider for the given state.
///
/// The panel moves with its entity, so it stays hoverable and clickable where
/// it is drawn.
pub(crate) fn set_door_open(
    commands: &mut Commands,
    entity: Entity,
    panel: DoorPanel,
    half_width: f32,
    open: bool,
) {
    let mut door = commands.entity(entity);
    if open {
        door.insert((
            open_transform(panel.closed, half_width),
            ColliderDisabled,
            ExcludeColliderFromNavmesh,
        ));
    } else {
        door.insert(panel.closed)
            .remove::<(ColliderDisabled, ExcludeColliderFromNavmesh)>();
    }
}

/// Applies [`GameEvent::DoorStateChanged`] to the door entities.
pub(crate) fn apply_door_events(
    mut commands: Commands,
    mut events: MessageReader<SimEvent>,
    doors: Query<(Entity, &InteractableEntity, &DoorPanel)>,
) {
    for event in events.read() {
        let GameEvent::DoorStateChanged { target_uid, open } = event.0 else {
            continue;
        };
        if let Some((entity, door, panel)) = doors.iter().find(|(_, i, _)| i.uid == target_uid) {
            set_door_open(&mut commands, entity, *panel, door.half_extents.x, open);
        }
    }
}
